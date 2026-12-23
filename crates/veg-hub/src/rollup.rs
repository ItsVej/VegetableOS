//! Five-minute last-observation rollups, seven-day retention and fixed cardinality.
//! SQLite reuses freed pages; `max_page_count` is a hard 1 GiB ceiling (no WAL).
use crate::alerts::{self, Notification};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use veg_common::monitoring::Sample;
pub const RETENTION: i64 = 7 * 86400;
#[derive(Debug)]
pub struct Store {
    db: Connection,
    started_at: i64,
}
/// Clone the database handle under the inbox lock, then do all SQLite work on
/// the blocking pool under its own mutex. Never hold the inbox across disk I/O.
pub async fn run<T: Send + 'static>(
    inbox: &std::sync::Arc<tokio::sync::Mutex<crate::nodeapi::Inbox>>,
    work: impl FnOnce(&mut Store) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (store, push, adoption) = {
        let inbox = inbox.lock().await;
        (
            inbox.monitoring.clone().ok_or("monitoring unavailable")?,
            inbox.push.clone(),
            inbox.adoption.clone(),
        )
    };
    let (result, push, events) = tokio::task::spawn_blocking(move || {
        let mut guard = store.lock().map_err(|_| "monitoring mutex poisoned")?;
        let before: i64 = guard
            .db
            .query_row("SELECT coalesce(max(id),0) FROM alerts", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let result = work(&mut guard)?;
        // Select committed alert rows while serialized, then release SQLite before network I/O.
        let mut events = if let Some(push) = &push {
            guard.push_events(before).unwrap_or_else(|_| {
                // The sample is committed. Advisory push failure must not reject it.
                push.failure();
                Vec::new()
            })
        } else {
            Vec::new()
        };
        // A PC that its owner keeps using sleeps every night. Canopy still shows it as offline.
        events.retain(|(id, rule)| {
            !matches!(rule.as_str(), "node_offline" | "node_recovered")
                || !guard.node_of(*id).is_some_and(|node| {
                    adoption
                        .as_ref()
                        .and_then(|hub| hub.lock().ok())
                        .is_some_and(|hub| hub.inside_a_pc(&node))
                })
        });
        drop(guard);
        Ok::<_, String>((result, push, events))
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(push) = push.filter(|_| !events.is_empty()) {
        tokio::task::spawn_blocking(move || {
            for (id, rule) in events {
                use crate::push::AlertKind;
                let kind = match rule.trim_end_matches("_recovered") {
                    "pool" => AlertKind::Pool,
                    "snapshots_stale" => AlertKind::SnapshotsStale,
                    "on_battery" => AlertKind::OnBattery,
                    "battery_low" => AlertKind::BatteryLow,
                    "memory_pressure" => AlertKind::Memory,
                    // Historical decoding only: decision 64 retired spending ceilings and alerts.
                    "spend_near_ceiling" => AlertKind::Spend,
                    "stuck_vm" => AlertKind::Stuck,
                    "workspace_off" => AlertKind::Off,
                    "node_offline" | "node" => AlertKind::Offline,
                    _ => continue,
                };
                let _ = push.notify(crate::push::Event::Alert(kind, id));
            }
        });
    }
    Ok(result)
}
impl Store {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let db = Connection::open(path).map_err(|e| e.to_string())?;
        db.busy_timeout(std::time::Duration::from_secs(1))
            .map_err(|e| e.to_string())?;
        db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA max_page_count=262144;
            CREATE TABLE IF NOT EXISTS samples(node TEXT NOT NULL,bucket INTEGER NOT NULL,observed INTEGER NOT NULL,payload TEXT NOT NULL,PRIMARY KEY(node,bucket));
            CREATE TABLE IF NOT EXISTS nodes(node TEXT PRIMARY KEY,last_seen INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS alerts(id INTEGER PRIMARY KEY AUTOINCREMENT,node TEXT NOT NULL,workspace TEXT NOT NULL,rule TEXT NOT NULL,observed INTEGER NOT NULL,bucket INTEGER NOT NULL,UNIQUE(node,workspace,rule,bucket));
            CREATE TABLE IF NOT EXISTS offline(node TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS active(node TEXT NOT NULL,workspace TEXT NOT NULL,rule TEXT NOT NULL,PRIMARY KEY(node,workspace,rule));
            CREATE TABLE IF NOT EXISTS missing(node TEXT NOT NULL,workspace TEXT NOT NULL,since INTEGER NOT NULL,PRIMARY KEY(node,workspace));
            CREATE TABLE IF NOT EXISTS quiet(node TEXT NOT NULL,workspace TEXT NOT NULL,written REAL NOT NULL,sent REAL NOT NULL,bucket INTEGER NOT NULL,times INTEGER NOT NULL,PRIMARY KEY(node,workspace));").map_err(|e|e.to_string())?;
        // Existing active rows may predate retained history. Preserve unknown start
        // times and measurements rather than claiming a later sample caused them.
        db.execute_batch("CREATE TABLE IF NOT EXISTS power_recovery(node TEXT PRIMARY KEY, samples INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS active_details(node TEXT,workspace TEXT,rule TEXT,id INTEGER,observed INTEGER,metrics TEXT NOT NULL,PRIMARY KEY(node,workspace,rule));
            INSERT OR IGNORE INTO active_details SELECT a.node,a.workspace,a.rule,h.id,h.observed,'{}' FROM active a LEFT JOIN alerts h ON h.id=(SELECT max(id) FROM alerts WHERE node=a.node AND workspace=a.workspace AND rule=a.rule);").map_err(|e| e.to_string())?;
        Ok(Self {
            db,
            started_at: now(),
        })
    }
    /// Suppress both edges of outages first observed during the restart grace period.
    /// The canonical history is unchanged, including a recovery after grace expires.
    fn push_events(&self, after: i64) -> Result<Vec<(i64, String)>, String> {
        let mut stmt = self
            .db
            .prepare(
                "SELECT a.id,a.rule,CASE a.rule
                WHEN 'node_offline' THEN a.observed
                WHEN 'node_recovered' THEN (SELECT o.observed FROM alerts o
                    WHERE o.node=a.node AND o.rule='node_offline' AND o.id<a.id
                    ORDER BY o.id DESC LIMIT 1)
                END FROM alerts a WHERE a.id>? ORDER BY a.id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([after], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut events = Vec::new();
        for row in rows {
            let (id, rule, outage_start) = row.map_err(|e| e.to_string())?;
            if !outage_start
                .is_some_and(|t| t >= self.started_at && t < self.started_at.saturating_add(300))
            {
                events.push((id, rule));
            }
        }
        Ok(events)
    }
    fn node_of(&self, alert: i64) -> Option<String> {
        self.db
            .query_row("SELECT node FROM alerts WHERE id=?", [alert], |r| r.get(0))
            .ok()
    }
    pub fn register(&self, node: &str, now: i64) -> Result<(), String> {
        if !veg_common::validation::valid_team(node) {
            return Err("invalid node".into());
        }
        self.db
            .execute(
                "INSERT OR IGNORE INTO nodes VALUES(?,?)",
                params![node, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn ingest(&mut self, node: &str, sample: &Sample, now: i64) -> Result<(), String> {
        let mut sample = sample.clone();
        let dropped = sample.sanitize_workspaces();
        if dropped > 0 {
            eprintln!("monitoring: dropped {dropped} invalid workspace entries");
        }
        sample.validate()?;
        if !veg_common::validation::valid_team(node)
            || now < 0
            || serde_json::to_vec(&sample)
                .map_err(|e| e.to_string())?
                .len()
                > 16384
        {
            return Err("invalid telemetry".into());
        }
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        age_nodes(&tx, now)?;
        let recovered = tx
            .execute("DELETE FROM offline WHERE node=?", [node])
            .map_err(|e| e.to_string())?;
        if recovered > 0 {
            record(&tx, node, "", "node_recovered", now)?;
        }
        let count: i64 = tx
            .query_row("SELECT count(*) FROM nodes WHERE node<>?", [node], |r| {
                r.get(0)
            })
            .map_err(|e| e.to_string())?;
        if count >= 16 {
            return Err("node limit".into());
        }
        tx.execute("INSERT INTO nodes VALUES(?,?) ON CONFLICT(node) DO UPDATE SET last_seen=excluded.last_seen",params![node,now]).map_err(|e|e.to_string())?;
        tx.execute("INSERT INTO samples VALUES(?,?,?,?) ON CONFLICT(node,bucket) DO UPDATE SET observed=excluded.observed,payload=excluded.payload",params![node,now/300,now,serde_json::to_string(&sample).map_err(|e|e.to_string())?]).map_err(|e|e.to_string())?;
        let mut current = alerts::rules(&sample);
        // A running VM is stuck when its metrics are gone, or when it does nothing at all.
        // Idle CPU is never interpreted as stuck. Recovery/removal resets the timer.
        for name in quiet(&tx, node, &sample, now)? {
            current.push((name, "stuck_vm"));
        }
        let mut previous = tx
            .prepare("SELECT workspace FROM missing WHERE node=?")
            .map_err(|e| e.to_string())?;
        let names = previous
            .query_map([node], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(previous);
        for name in names {
            if !sample
                .workspaces
                .get(&name)
                .is_some_and(|m| m.get("metrics_missing") == Some(&1.0))
            {
                tx.execute(
                    "DELETE FROM missing WHERE node=? AND workspace=?",
                    params![node, name],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        for (name, m) in &sample.workspaces {
            if m.get("metrics_missing") == Some(&1.0) {
                tx.execute(
                    "INSERT OR IGNORE INTO missing VALUES(?,?,?)",
                    params![node, name, now],
                )
                .map_err(|e| e.to_string())?;
                let since: i64 = tx
                    .query_row(
                        "SELECT since FROM missing WHERE node=? AND workspace=?",
                        params![node, name],
                        |r| r.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                if now - since >= alerts::STUCK_SECONDS
                    && !current.iter().any(|(w, r)| w == name && *r == "stuck_vm")
                {
                    current.push((name.clone(), "stuck_vm"));
                }
            }
        }
        transitions(&tx, node, &current, now, &sample)?;
        tx.commit().map_err(|e| e.to_string())?;
        self.maintain(now)
    }
    /// Drop a removed machine's measurements and alerts. Its ledger stays.
    pub fn forget(&mut self, node: &str) -> Result<(), String> {
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        for table in [
            "samples",
            "alerts",
            "missing",
            "quiet",
            "offline",
            "active",
            "active_details",
            "power_recovery",
            "nodes",
        ] {
            tx.execute(&format!("DELETE FROM {table} WHERE node=?"), [node])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }
    pub fn maintain(&mut self, now: i64) -> Result<(), String> {
        let tx = self.db.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM samples WHERE observed<=?", [now - RETENTION])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM alerts WHERE observed<=?", [now - RETENTION])
            .map_err(|e| e.to_string())?;
        age_nodes(&tx, now)?;
        let mut stmt = tx
            .prepare("SELECT node FROM nodes WHERE last_seen<=? AND node NOT IN (SELECT node FROM offline)")
            .map_err(|e| e.to_string())?;
        let nodes = stmt
            .query_map([now - alerts::OFFLINE_SECONDS], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);
        for node in nodes {
            tx.execute("INSERT INTO offline VALUES(?)", [&node])
                .map_err(|e| e.to_string())?;
            record(&tx, &node, "", "node_offline", now)?;
        }
        tx.commit().map_err(|e| e.to_string())
    }
    /// Read-only fleet MCP seam. Caller must authenticate and authorize the exact
    /// node/workspace before invoking; this function only reads and never approves. At most 2016 points;
    /// workspace projection never returns another workspace's measurements.
    pub fn query(&self, node: &str, workspace: Option<&str>) -> Result<Value, String> {
        let mut stmt = self
            .db
            .prepare(
                "SELECT observed,payload FROM samples WHERE node=? ORDER BY bucket DESC LIMIT 2016",
            )
            .map_err(|e| e.to_string())?;
        let points = stmt
            .query_map([node], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        for row in points {
            let (time, text) = row.map_err(|e| e.to_string())?;
            let s: Sample = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            result.push(json!({"observed_at":time,"metrics":match workspace {Some(w)=>s.workspaces.get(w).cloned().unwrap_or_default(),None=>s.host}}));
        }
        result.reverse();
        let workspaces: Vec<String> = if workspace.is_none() {
            let latest: Option<String> = self
                .db
                .query_row(
                    "SELECT payload FROM samples WHERE node=? ORDER BY bucket DESC LIMIT 1",
                    [node],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            match latest {
                Some(text) => serde_json::from_str::<Sample>(&text)
                    .map_err(|e| e.to_string())?
                    .workspaces
                    .into_keys()
                    .collect(),
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let after: i64 = self
            .db
            .query_row(
                "SELECT coalesce(max(id),0)-256 FROM alerts WHERE node=?",
                [node],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let notifications = self.notifications(node, after)?;
        let notifications: Vec<_> = notifications
            .into_iter()
            .filter(|a| workspace.is_none_or(|w| a.workspace.is_empty() || a.workspace == w))
            .collect();
        Ok(
            json!({"node":node,"workspace":workspace,"trust":"untrusted","workspaces":workspaces,"points":result,"alerts":notifications,"active_alerts":self.active_alerts(node, workspace)?}),
        )
    }
    /// Current state, independent of the bounded transition history. Offline
    /// `last_seen` is stable until recovery removes the offline row.
    fn active_alerts(&self, node: &str, workspace: Option<&str>) -> Result<Vec<Value>, String> {
        let mut stmt = self.db.prepare("SELECT d.id,d.workspace,d.rule,d.observed,d.metrics,NULL FROM active_details d JOIN active a USING(node,workspace,rule) WHERE d.node=?1
            UNION ALL SELECT (SELECT max(id) FROM alerts WHERE node=o.node AND rule='node_offline'),'', 'node_offline', (SELECT max(observed) FROM alerts WHERE node=o.node AND rule='node_offline'),'{}',n.last_seen FROM offline o JOIN nodes n USING(node) WHERE o.node=?1").map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([node], |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut result = Vec::new();
        for row in rows {
            let (id, w, rule, observed, metrics, last_seen) = row.map_err(|e| e.to_string())?;
            if workspace.is_none_or(|wanted| w.is_empty() || w == wanted) {
                let metrics: Value = if workspace.is_some() && w.is_empty() {
                    json!({}) // Workspace projection never exposes host measurements.
                } else {
                    serde_json::from_str(&metrics).map_err(|e| e.to_string())?
                };
                result.push(json!({"id":id,"node":node,"workspace":w,"rule":rule,"observed_at":observed,"metrics":metrics,"last_seen":last_seen}));
            }
        }
        Ok(result)
    }
    /// Push hook: bounded persisted events after a delivery cursor, with fixed rule names.
    pub fn notifications(&self, node: &str, after: i64) -> Result<Vec<Notification>, String> {
        let mut stmt=self.db.prepare("SELECT id,node,workspace,rule,observed FROM alerts WHERE node=? AND id>? ORDER BY id LIMIT 256").map_err(|e|e.to_string())?;
        stmt.query_map(params![node, after], |r| {
            Ok(Notification {
                id: r.get(0)?,
                node: r.get(1)?,
                workspace: r.get(2)?,
                rule: r.get(3)?,
                observed_at: r.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
    }
    pub fn ledger(&mut self, node: &str, day: u64, text: &str) -> Result<(), String> {
        let day = i64::try_from(day).map_err(|_| "invalid export day")?;
        if day < now() / 86400 - 7 || day >= now() / 86400 {
            return Err("export outside retention window".into());
        }
        if !veg_common::validation::valid_team(node) || text.len() > 8 * 1024 * 1024 {
            return Err("invalid export".into());
        }
        // Export rows remain opaque untrusted node data, including any claimed trust field.
        for line in text.lines() {
            serde_json::from_str::<Value>(line).map_err(|_| "invalid JSONL")?;
        }
        self.db.execute_batch("CREATE TABLE IF NOT EXISTS ledger_exports(node TEXT, day INTEGER, payload TEXT, PRIMARY KEY(node,day))").map_err(|e| e.to_string())?;
        self.db.execute("INSERT INTO ledger_exports VALUES(?,?,?) ON CONFLICT(node,day) DO UPDATE SET payload=excluded.payload", rusqlite::params![node,day,text]).map_err(|e| e.to_string())?;
        self.db
            .execute(
                "DELETE FROM ledger_exports WHERE day < ?",
                [now() / 86400 - 7],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn ledgers(&self) -> Result<Value, String> {
        let exists: i64 = self
            .db
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='ledger_exports'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if exists == 0 {
            return Ok(json!([]));
        }
        let mut stmt = self
            .db
            .prepare("SELECT node,day,payload FROM ledger_exports ORDER BY node,day")
            .map_err(|e| e.to_string())?;
        let rows = stmt.query_map([], |r| Ok(json!({"node":r.get::<_,String>(0)?,"day":r.get::<_,i64>(1)?,"jsonl":r.get::<_,String>(2)?,"trust":"untrusted"}))).map_err(|e|e.to_string())?.collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        Ok(json!(rows))
    }
    pub fn available(&self, node: &str) -> Result<(), String> {
        let seen: Option<i64> = self
            .db
            .query_row("SELECT last_seen FROM nodes WHERE node=?", [node], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        match seen {
            None => Err("unknown node".into()),
            Some(t) if now().saturating_sub(t) >= 120 => Err("node is offline".into()),
            Some(_) => Ok(()),
        }
    }
    pub fn nodes(&self) -> Result<Value, String> {
        let mut stmt = self
            .db
            .prepare("SELECT node,last_seen FROM nodes ORDER BY node LIMIT 16")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(json!({"node":r.get::<_,String>(0)?,"last_seen":r.get::<_,i64>(1)?}))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(json!(rows))
    }
}
/// Workspaces that run but have neither written nor sent a byte for `QUIET_SAMPLES` samples in a
/// row. Even an idle system writes its log and asks for the time; one that hangs does neither,
/// while its counters still read well. Samples count, not hours: a laptop that slept is no sign.
/// A sample without counters, or of a paused workspace, says nothing and changes nothing.
fn quiet(db: &Connection, node: &str, sample: &Sample, now: i64) -> Result<Vec<String>, String> {
    let mut stmt = db
        .prepare("SELECT workspace FROM quiet WHERE node=?")
        .map_err(|e| e.to_string())?;
    let known = stmt
        .query_map([node], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for name in known {
        if !sample.workspaces.contains_key(&name) {
            db.execute(
                "DELETE FROM quiet WHERE node=? AND workspace=?",
                params![node, name],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    let mut stuck = Vec::new();
    for (name, metrics) in &sample.workspaces {
        let counted = match (
            metrics.get("metrics_missing"),
            metrics.get("disk_written_bytes"),
            metrics.get("network_sent_bytes"),
        ) {
            (Some(&0.0), Some(written), Some(sent)) => Some((written, sent)),
            _ => None,
        };
        let times: i64 = if let Some((written, sent)) = counted {
            db.query_row(
                "INSERT INTO quiet VALUES(?,?,?,?,?,0) ON CONFLICT(node,workspace) DO UPDATE SET
                    times=CASE WHEN written<>excluded.written OR sent<>excluded.sent THEN 0
                        WHEN bucket<>excluded.bucket THEN times+1 ELSE times END,
                    written=excluded.written,sent=excluded.sent,bucket=excluded.bucket
                RETURNING times",
                params![node, name, written, sent, now / 300],
                |r| r.get(0),
            )
        } else {
            db.query_row(
                "SELECT coalesce(max(times),0) FROM quiet WHERE node=? AND workspace=?",
                params![node, name],
                |r| r.get(0),
            )
        }
        .map_err(|e| e.to_string())?;
        if times >= alerts::QUIET_SAMPLES {
            stuck.push(name.clone());
        }
    }
    Ok(stuck)
}
fn transitions(
    db: &Connection,
    node: &str,
    current: &[(String, &str)],
    now: i64,
    sample: &Sample,
) -> Result<(), String> {
    let mut stmt = db
        .prepare("SELECT workspace,rule FROM active WHERE node=?")
        .map_err(|e| e.to_string())?;
    let previous = stmt
        .query_map([node], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);
    // Three consecutive external-power readings prevent charger flapping from
    // producing a fire/recovery push on every telemetry sample. Missing data resets.
    if sample.host.get("on_battery") == Some(&0.0) {
        db.execute("INSERT INTO power_recovery VALUES (?,1) ON CONFLICT(node) DO UPDATE SET samples=MIN(samples+1,3)", [node]).map_err(|e| e.to_string())?;
    } else {
        db.execute("DELETE FROM power_recovery WHERE node=?", [node])
            .map_err(|e| e.to_string())?;
    }
    let power_samples: i64 = db
        .query_row(
            "SELECT samples FROM power_recovery WHERE node=?",
            [node],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .unwrap_or(0);
    let mut current = current.to_vec();
    for (workspace, rule) in &previous {
        if !workspace.is_empty() {
            continue;
        }
        let retain = match rule.as_str() {
            "on_battery" => power_samples < 3,
            "battery_low" => {
                let firing: String = db.query_row(
                    "SELECT metrics FROM active_details WHERE node=? AND workspace='' AND rule='battery_low'",
                    [node], |r| r.get(0),
                ).map_err(|e| e.to_string())?;
                let firing: Value = serde_json::from_str(&firing).map_err(|e| e.to_string())?;
                // An alert fired while discharging keeps its recovery threshold after plugging in.
                let threshold =
                    if firing["on_battery"] == 1.0 || sample.host.get("on_battery") == Some(&1.0) {
                        25.0
                    } else {
                        15.0
                    };
                !sample.host.contains_key("on_battery")
                    || sample
                        .host
                        .get("battery_percent")
                        .is_none_or(|v| *v <= threshold)
            }
            _ => false,
        };
        if retain && !current.iter().any(|(w, r)| w == workspace && r == rule) {
            current.push((workspace.clone(), rule.as_str()));
        }
    }
    for (workspace, rule) in &previous {
        if !current.iter().any(|(w, r)| w == workspace && r == rule) {
            record(db, node, workspace, &format!("{rule}_recovered"), now)?;
            db.execute(
                "DELETE FROM active_details WHERE node=? AND workspace=? AND rule=?",
                params![node, workspace, rule],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    db.execute("DELETE FROM active WHERE node=?", [node])
        .map_err(|e| e.to_string())?;
    for (workspace, rule) in &current {
        if !previous.iter().any(|(w, r)| w == workspace && r == rule) {
            record(db, node, workspace, rule, now)?;
            let metrics = if workspace.is_empty() {
                Some(&sample.host)
            } else {
                sample.workspaces.get(workspace)
            };
            db.execute("INSERT OR REPLACE INTO active_details VALUES(?,?,?,(SELECT max(id) FROM alerts),?,?)",params![node,workspace,rule,now,serde_json::to_string(&metrics.cloned().unwrap_or_default()).map_err(|e|e.to_string())?]).map_err(|e|e.to_string())?;
        }
        db.execute(
            "INSERT INTO active VALUES(?,?,?)",
            params![node, workspace, rule],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn age_nodes(db: &Connection, now: i64) -> Result<(), String> {
    for table in ["missing", "quiet", "offline", "active", "active_details"] {
        db.execute(
            &format!(
                "DELETE FROM {table} WHERE node IN (SELECT node FROM nodes WHERE last_seen<=?)"
            ),
            [now - RETENTION],
        )
        .map_err(|e| e.to_string())?;
    }
    db.execute("DELETE FROM nodes WHERE last_seen<=?", [now - RETENTION])
        .map_err(|e| e.to_string())?;
    Ok(())
}
fn record(
    db: &Connection,
    node: &str,
    workspace: &str,
    rule: &str,
    now: i64,
) -> Result<(), String> {
    // Producers invoke this only on transitions. Multiple edges in one second are distinct.
    // Keep the legacy bucket column/UNIQUE constraint for existing databases. The
    // bucket is now a distinct sequence, not a time bucket or a deduplication rule;
    // the active table enforces transition-only recording.
    db.execute(
        "INSERT INTO alerts(node,workspace,rule,observed,bucket) VALUES(?,?,?,?,?)",
        params![
            node,
            workspace,
            rule,
            now,
            db.query_row("SELECT coalesce(max(id),0)+1 FROM alerts", [], |r| r
                .get::<_, i64>(0))
                .map_err(|e| e.to_string())?
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn active_state_excludes_recovery_and_preserves_firing_values() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let mut sample = Sample {
            host: [
                ("on_battery".into(), 1.0),
                ("battery_percent".into(), 20.0),
                ("pool_data_percent".into(), 87.0),
                ("memory_psi".into(), 12.0),
                ("spend_percent".into(), 95.0),
            ]
            .into(),
            ..Default::default()
        };
        sample
            .workspaces
            .insert("vm".into(), [("metrics_missing".into(), 1.0)].into());
        for t in [1000, 1100, 1200, 1300] {
            db.ingest("node", &sample, t).unwrap();
        }
        let active = db.query("node", None).unwrap()["active_alerts"].clone();
        assert_eq!(active.as_array().unwrap().len(), 5);
        let pool = active
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["rule"] == "pool")
            .unwrap();
        assert_eq!(pool["observed_at"], 1000);
        assert_eq!(pool["metrics"]["pool_data_percent"], 87.0);
        sample.host.insert("pool_data_percent".into(), 99.0);
        db.ingest("node", &sample, 1301).unwrap();
        assert_eq!(db.query("node", None).unwrap()["active_alerts"], active);
        db.maintain(1481).unwrap();
        let offline = db
            .active_alerts("node", None)
            .unwrap()
            .into_iter()
            .find(|a| a["rule"] == "node_offline")
            .unwrap();
        assert_eq!(offline["last_seen"], 1301);
        assert_eq!(offline["observed_at"], 1481);
        db.ingest(
            "node",
            &Sample {
                host: [("on_battery".into(), 0.0), ("battery_percent".into(), 26.0)].into(),
                ..Default::default()
            },
            1482,
        )
        .unwrap();
        let charging = Sample {
            host: [("on_battery".into(), 0.0), ("battery_percent".into(), 26.0)].into(),
            ..Default::default()
        };
        db.ingest("node", &charging, 1483).unwrap();
        db.ingest("node", &charging, 1484).unwrap();
        assert!(
            db.query("node", None).unwrap()["active_alerts"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let history = db.notifications("node", 0).unwrap();
        for rule in [
            "on_battery_recovered",
            "battery_low_recovered",
            "node_recovered",
            "pool_recovered",
            "memory_pressure_recovered",
            "stuck_vm_recovered",
        ] {
            assert!(history.iter().any(|a| a.rule == rule));
        }
    }
    #[test]
    fn active_details_survive_history_retention_and_database_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("monitoring.sqlite");
        let mut db = Store::open(&path).unwrap();
        let mut sample = Sample::default();
        sample.host.insert("pool_data_percent".into(), 87.0);
        db.ingest("node", &sample, 1000).unwrap();
        let active = db.active_alerts("node", None).unwrap();
        sample.host.insert("pool_data_percent".into(), 99.0);
        // Keep the node registered, while the original event ages out.
        db.ingest("node", &sample, RETENTION).unwrap();
        db.ingest("node", &sample, RETENTION + 1001).unwrap();
        assert!(db.notifications("node", 0).unwrap().is_empty());
        drop(db);
        let db = Store::open(&path).unwrap();
        assert_eq!(db.active_alerts("node", None).unwrap(), active);
        assert_eq!(
            db.active_alerts("node", Some("vm")).unwrap()[0]["metrics"],
            json!({})
        );
    }

    #[test]
    fn legacy_active_rows_have_no_invented_measurements() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("monitoring.sqlite");
        let mut db = Store::open(&path).unwrap();
        let mut sample = Sample::default();
        sample.host.insert("pool_data_percent".into(), 87.0);
        db.ingest("node", &sample, 1000).unwrap();
        db.db.execute_batch("DROP TABLE active_details").unwrap();
        drop(db);
        let db = Store::open(&path).unwrap();
        let active = db.active_alerts("node", None).unwrap();
        assert_eq!(active[0]["observed_at"], 1000);
        assert_eq!(active[0]["metrics"], json!({}));
    }
    #[tokio::test]
    async fn push_selection_failure_does_not_reject_saved_sample() {
        use std::sync::{Arc, Mutex};
        let temp = tempfile::tempdir().unwrap();
        let push = crate::push::Push::open(temp.path()).unwrap();
        let store = Arc::new(Mutex::new(
            Store::open(std::path::Path::new(":memory:")).unwrap(),
        ));
        let inbox = Arc::new(tokio::sync::Mutex::new(crate::nodeapi::Inbox {
            push: Some(push.clone()),
            monitoring: Some(store.clone()),
            ..Default::default()
        }));
        run(&inbox, |store| {
            store.ingest("node", &Sample::default(), 1000)?;
            // Fail only push selection, after a successful commit.
            store
                .db
                .execute_batch("ALTER TABLE alerts RENAME COLUMN rule TO unavailable")
                .map_err(|e| e.to_string())
        })
        .await
        .unwrap();
        assert_eq!(
            store
                .lock()
                .unwrap()
                .db
                .query_row("SELECT count(*) FROM samples", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(push.failure_count_for_test(), 1);
    }
    #[test]
    fn unknown_workspaces_do_not_make_the_host_offline_or_raise_missing_alerts() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let mut sample = Sample::default();
        sample
            .workspaces
            .insert("vm".into(), [("metrics_missing".into(), 1.0)].into());
        db.ingest("node", &sample, 1000).unwrap();
        sample.workspaces.clear();
        sample.host.insert("cpu_percent".into(), 12.0);
        for now in [1100, 1200, 1300, 1400] {
            db.ingest("node", &sample, now).unwrap();
            assert!(db.notifications("node", 0).unwrap().is_empty());
        }
        // A new missing observation must start a fresh timer.
        sample
            .workspaces
            .insert("vm".into(), [("metrics_missing".into(), 1.0)].into());
        db.ingest("node", &sample, 1401).unwrap();
        assert!(db.notifications("node", 0).unwrap().is_empty());
    }
    #[test]
    fn a_running_workspace_that_does_nothing_for_an_hour_is_stuck() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let sample = |disk: f64, sent: f64, cpu: f64| {
            let mut s = Sample::default();
            s.workspaces.insert(
                "vm".into(),
                [
                    ("metrics_missing".into(), 0.0),
                    ("disk_written_bytes".into(), disk),
                    ("network_sent_bytes".into(), sent),
                    ("cpu_seconds".into(), cpu),
                ]
                .into(),
            );
            s
        };
        let stuck = |db: &Store| {
            let rules: Vec<_> = db
                .notifications("node", 0)
                .unwrap()
                .into_iter()
                .filter(|a| a.rule.starts_with("stuck_vm"))
                .map(|a| (a.workspace, a.rule))
                .collect();
            rules
        };
        let mut now = 300_000;
        // Either sign of life is enough, however rare, and a busy CPU is none.
        for i in 0..30 {
            let i = f64::from(i);
            db.ingest("node", &sample((i / 11.0).floor(), 5.0, i), now)
                .unwrap();
            now += 300;
        }
        for i in 0..30 {
            db.ingest("node", &sample(2.0, 6.0 + f64::from(i / 11), 9.0), now)
                .unwrap();
            now += 300;
        }
        assert!(stuck(&db).is_empty());
        // Many samples within five minutes count once, and time nobody measured does not count.
        db.ingest("node", &sample(3.0, 9.0, 9.0), now).unwrap();
        for _ in 0..50 {
            db.ingest("node", &sample(3.0, 9.0, 9.0), now + 1).unwrap();
        }
        now += 36_000;
        for i in 0..11 {
            db.ingest("node", &sample(3.0, 9.0, f64::from(i)), now)
                .unwrap();
            now += 300;
        }
        assert!(stuck(&db).is_empty());
        db.ingest("node", &sample(3.0, 9.0, 99.0), now).unwrap();
        assert_eq!(stuck(&db), [("vm".to_owned(), "stuck_vm".to_owned())]);
        // It says so once, and takes it back when the workspace works again.
        db.ingest("node", &sample(3.0, 9.0, 99.0), now + 300)
            .unwrap();
        assert_eq!(stuck(&db).len(), 1);
        // One failed reading is no recovery.
        let mut unread = Sample::default();
        unread.workspaces.insert("vm".into(), [].into());
        db.ingest("node", &unread, now + 301).unwrap();
        assert_eq!(stuck(&db).len(), 1);
        db.ingest("node", &sample(4.0, 9.0, 99.0), now + 600)
            .unwrap();
        db.ingest("node", &sample(4.0, 9.0, 99.0), now + 900)
            .unwrap();
        assert_eq!(stuck(&db).iter().filter(|a| a.1 == "stuck_vm").count(), 1);
        // A stopped workspace starts afresh.
        for i in 0..9 {
            db.ingest("node", &sample(4.0, 9.0, 99.0), now + 1200 + i * 300)
                .unwrap();
        }
        db.ingest("node", &Sample::default(), now + 3900).unwrap();
        for i in 0..12 {
            db.ingest("node", &sample(4.0, 9.0, 99.0), now + 4200 + i * 300)
                .unwrap();
        }
        assert_eq!(stuck(&db).iter().filter(|a| a.1 == "stuck_vm").count(), 1);
        // A frosted machine still reads the counters of its paused workspaces, which stand still.
        let mut paused = sample(5.0, 9.0, 99.0);
        db.ingest("node", &paused, now + 7800).unwrap();
        paused
            .workspaces
            .get_mut("vm")
            .unwrap()
            .remove("metrics_missing");
        for i in 0..20 {
            db.ingest("node", &paused, now + 8100 + i * 300).unwrap();
        }
        assert_eq!(stuck(&db).iter().filter(|a| a.1 == "stuck_vm").count(), 1);
        db.forget("node").unwrap();
        let left: i64 = db
            .db
            .query_row("SELECT count(*) FROM quiet", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
    #[test]
    fn rollups_pruning_and_liveness() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let mut s = Sample::default();
        s.host.insert("cpu_percent".into(), 10.0);
        s.workspaces
            .insert("vm".into(), [("metrics_missing".into(), 1.0)].into());
        db.ingest("node", &s, 1000).unwrap();
        s.host.insert("cpu_percent".into(), 20.0);
        db.ingest("node", &s, 1001).unwrap();
        assert_eq!(
            db.query("node", None).unwrap()["points"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.query("node", None).unwrap()["points"][0]["metrics"]["cpu_percent"],
            20.0
        );
        db.maintain(1180).unwrap();
        assert!(db.notifications("node", 0).unwrap().is_empty());
        db.maintain(1181).unwrap();
        assert_eq!(db.notifications("node", 0).unwrap()[0].rule, "node_offline");
        db.ingest("node", &s, 1299).unwrap();
        assert!(
            !db.notifications("node", 0)
                .unwrap()
                .iter()
                .any(|a| a.rule == "stuck_vm")
        );
        db.ingest("node", &s, 1300).unwrap();
        assert!(
            db.notifications("node", 0)
                .unwrap()
                .iter()
                .any(|a| a.rule == "stuck_vm")
        );
        db.maintain(1300 + RETENTION).unwrap();
        assert!(
            db.query("node", None).unwrap()["points"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            db.query("node", Some("vm")).unwrap()["points"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }
}

#[cfg(test)]
mod persistence_tests {
    use super::*;
    #[test]
    fn persistence_projection_cursor_and_limits() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("monitoring.sqlite");
        let mut s = Sample::default();
        s.host.insert("pool_data_percent".into(), 80.0);
        s.workspaces
            .insert("one".into(), [("memory_bytes".into(), 123.0)].into());
        s.workspaces
            .insert("two".into(), [("memory_bytes".into(), 456.0)].into());
        let mut store = Store::open(&path).unwrap();
        store.ingest("node", &s, 1000).unwrap();
        let cursor = store.notifications("node", 0).unwrap()[0].id;
        drop(store);
        let mut store = Store::open(&path).unwrap();
        let projection = store.query("node", Some("one")).unwrap();
        assert_eq!(projection["points"][0]["metrics"]["memory_bytes"], 123.0);
        assert!(!projection.to_string().contains("456"));
        store.maintain(1000 + RETENTION).unwrap();
        store.ingest("node", &s, 1001 + RETENTION).unwrap();
        assert!(
            store
                .notifications("node", cursor)
                .unwrap()
                .iter()
                .all(|n| n.id > cursor)
        );
        for i in 0..15 {
            store
                .ingest(&format!("node-{i}"), &Sample::default(), 1001 + RETENTION)
                .unwrap();
        }
        assert!(store.ingest("extra", &s, 1001 + RETENTION).is_err());
    }
}

#[cfg(test)]
mod outage_tests {
    use super::*;
    #[test]
    fn outages_are_persistent_edges_and_old_nodes_release_capacity() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("metrics.sqlite");
        let mut store = Store::open(&path).unwrap();
        for i in 0..16 {
            store
                .ingest(&format!("n-{i}"), &Sample::default(), 1000)
                .unwrap();
        }
        for time in [1180, 1500, 1800] {
            store.maintain(time).unwrap();
        }
        assert_eq!(store.notifications("n-0", 0).unwrap().len(), 1);
        drop(store);
        let mut store = Store::open(&path).unwrap();
        store.maintain(2100).unwrap();
        assert_eq!(store.notifications("n-0", 0).unwrap().len(), 1);
        store.ingest("n-0", &Sample::default(), 2101).unwrap();
        let events = store.notifications("n-0", 0).unwrap();
        assert_eq!(events[1].rule, "node_recovered");
        store.maintain(2281).unwrap();
        assert_eq!(
            store.notifications("n-0", 0).unwrap()[2].rule,
            "node_offline"
        );
        store
            .ingest("new", &Sample::default(), 1000 + RETENTION)
            .unwrap();
        assert_eq!(store.nodes().unwrap().as_array().unwrap().len(), 2);
    }
}

#[cfg(test)]
mod restart_push_tests {
    use super::*;
    #[test]
    fn restart_outage_pair_is_silent_but_history_and_later_outages_survive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("monitoring.sqlite");
        let mut store = Store::open(&path).unwrap();
        store.ingest("node", &Sample::default(), 1000).unwrap();
        store
            .ingest("already-offline", &Sample::default(), 1000)
            .unwrap();
        store.maintain(1180).unwrap();
        store.ingest("node", &Sample::default(), 1181).unwrap();
        drop(store);
        let mut store = Store::open(&path).unwrap();
        store.started_at = 2000;
        let before = store
            .db
            .query_row("SELECT max(id) FROM alerts", [], |r| r.get::<_, i64>(0))
            .unwrap();
        store.maintain(2000).unwrap();
        assert!(store.push_events(before).unwrap().is_empty());
        // Recovery after the five-minute grace still belongs to the suppressed pair.
        let mut sample = Sample::default();
        sample.host.insert("pool_data_percent".into(), 80.0);
        store.ingest("node", &sample, 2400).unwrap();
        store
            .ingest("already-offline", &Sample::default(), 2400)
            .unwrap();
        let events = store.push_events(before).unwrap();
        assert_eq!(
            events
                .iter()
                .map(|(_, rule)| rule.as_str())
                .collect::<Vec<_>>(),
            ["pool", "node_recovered"]
        );
        let history = store.notifications("node", before).unwrap();
        assert_eq!(history[0].rule, "node_offline");
        assert_eq!(history[1].rule, "node_recovered");
        let cursor = events.last().unwrap().0;
        store.maintain(2580).unwrap();
        store.ingest("node", &sample, 2581).unwrap();
        let later = store.push_events(cursor).unwrap();
        assert_eq!(
            later
                .iter()
                .filter(|(_, rule)| rule == "node_offline")
                .count(),
            2
        );
        assert!(later.iter().any(|(_, rule)| rule == "node_recovered"));
    }
}

#[cfg(test)]
mod battery_tests {
    use super::*;
    #[test]
    fn flapping_charger_produces_one_push_until_stable_recovery() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        for (i, power) in [1.0, 0.0, 1.0, 0.0, 1.0, 0.0].into_iter().enumerate() {
            let sample = Sample {
                host: [("on_battery".into(), power)].into(),
                ..Default::default()
            };
            db.ingest("node", &sample, 1000 + i64::try_from(i).unwrap())
                .unwrap();
        }
        assert_eq!(db.active_alerts("node", None).unwrap().len(), 1);
        assert_eq!(db.push_events(0).unwrap().len(), 1);
    }
    #[test]
    fn battery_hysteresis_and_missing_readings() {
        for (firing_power, firing_percent, recovery) in [(1.0, 20.0, 25.0), (0.0, 10.0, 15.0)] {
            let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
            let mut sample = Sample {
                host: [
                    ("on_battery".into(), firing_power),
                    ("battery_percent".into(), firing_percent),
                ]
                .into(),
                ..Default::default()
            };
            db.ingest("node", &sample, 1000).unwrap();
            let initial = db.query("node", None).unwrap()["active_alerts"].clone();
            db.ingest("node", &Sample::default(), 1001).unwrap();
            assert_eq!(db.query("node", None).unwrap()["active_alerts"], initial);
            sample.host.remove("on_battery");
            sample.host.insert("battery_percent".into(), 100.0);
            db.ingest("node", &sample, 1002).unwrap();
            assert_eq!(db.query("node", None).unwrap()["active_alerts"], initial);
            sample.host.insert("on_battery".into(), 0.0);
            sample.host.insert("battery_percent".into(), recovery);
            db.ingest("node", &sample, 1003).unwrap();
            db.ingest("node", &sample, 1004).unwrap();
            for (offset, percent) in [11.0, 15.0, recovery].into_iter().enumerate() {
                sample.host.insert("battery_percent".into(), percent);
                db.ingest("node", &sample, 1005 + i64::try_from(offset).unwrap())
                    .unwrap();
                let active = db.query("node", None).unwrap()["active_alerts"].clone();
                assert_eq!(active.as_array().unwrap().len(), 1);
                assert_eq!(active[0]["rule"], "battery_low");
            }
            sample
                .host
                .insert("battery_percent".into(), recovery + 0.01);
            db.ingest("node", &sample, 1010).unwrap();
            assert!(
                db.query("node", None).unwrap()["active_alerts"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
        // Charging alerts also need the higher recovery boundary after unplugging.
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let mut sample = Sample {
            host: [("on_battery".into(), 0.0), ("battery_percent".into(), 10.0)].into(),
            ..Default::default()
        };
        db.ingest("node", &sample, 1000).unwrap();
        sample.host.insert("on_battery".into(), 1.0);
        for (offset, percent) in [20.0, 25.0, 25.01].into_iter().enumerate() {
            sample.host.insert("battery_percent".into(), percent);
            db.ingest("node", &sample, 1001 + i64::try_from(offset).unwrap())
                .unwrap();
            let active = db.query("node", None).unwrap()["active_alerts"].clone();
            assert_eq!(
                active
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|a| a["rule"] == "battery_low"),
                percent <= 25.0
            );
        }
    }
    #[test]
    fn battery_firing_values_recovery_and_push_events() {
        let mut db = Store::open(std::path::Path::new(":memory:")).unwrap();
        let mut sample = Sample {
            host: [("on_battery".into(), 1.0), ("battery_percent".into(), 20.0)].into(),
            ..Default::default()
        };
        db.ingest("node", &sample, 1000).unwrap();
        let active = db.query("node", None).unwrap()["active_alerts"].clone();
        assert_eq!(active.as_array().unwrap().len(), 2);
        for alert in active.as_array().unwrap() {
            assert_eq!(alert["metrics"]["battery_percent"], 20.0);
        }
        sample.host.insert("battery_percent".into(), 19.0);
        db.ingest("node", &sample, 1001).unwrap();
        assert_eq!(db.query("node", None).unwrap()["active_alerts"], active);
        sample.host.insert("on_battery".into(), 0.0);
        sample.host.insert("battery_percent".into(), 26.0);
        db.ingest("node", &sample, 1002).unwrap();
        db.ingest("node", &sample, 1003).unwrap();
        db.ingest("node", &sample, 1004).unwrap();
        assert!(
            db.query("node", None).unwrap()["active_alerts"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let events = db.push_events(0).unwrap();
        for rule in [
            "on_battery",
            "battery_low",
            "on_battery_recovered",
            "battery_low_recovered",
        ] {
            assert_eq!(events.iter().filter(|(_, r)| r == rule).count(), 1);
        }
    }
}
