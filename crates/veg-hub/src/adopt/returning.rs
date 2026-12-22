//! A machine whose certificate expired, or that joined after the hub's recovery copy was made,
//! asks to come back. It keeps its identity and its workspaces. Asking changes nothing: only
//! the owner's passkey lets it in.
use super::{ERROR, Hub, Machine, Operation, Result, Shared, delete, hostname, now, read, spend};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use veg_common::{identity, tls::member_leaf};
use zeroize::Zeroizing;

/// Machines ask again within a minute.
const PRESENT: u64 = 180;
/// An older certificate cannot take the place of one that asked this recently.
const REMEMBERED: u64 = 3600;

/// The new certificate and its key, as the machine receives them.
type Credential = Zeroizing<Vec<u8>>;
pub(super) struct Asking {
    machine: Machine,
    /// The TLS handshake proved that the machine holds the key of this fleet certificate.
    certificate: Vec<u8>,
    seen: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    node_key: Vec<u8>,
    name: String,
    model: String,
    disk_serial: String,
    /// Where it asks from, so that workspaces elsewhere can reach its own again.
    #[serde(skip)]
    address: Option<std::net::SocketAddr>,
}
pub(super) async fn answer(
    stream: &mut tokio_rustls::server::TlsStream<tokio::net::TcpStream>,
    hub: &Shared,
    certificate: &[u8],
) -> Result<()> {
    let mut question: Question = tokio::time::timeout(Duration::from_secs(5), read(stream))
        .await
        .map_err(|_| ERROR)??;
    let peer = stream.get_ref().0.peer_addr().map_err(|_| ERROR)?;
    question.address = Some(std::net::SocketAddr::new(peer.ip().to_canonical(), 4761));
    let approved = hub.lock().map_err(|_| ERROR)?.asks(certificate, question)?;
    let answer = match approved {
        Some(credential) => {
            let credential: Value = serde_json::from_slice(&credential).map_err(|_| ERROR)?;
            json!({"status":"approved","credential":credential})
        }
        None => json!({"status":"waiting"}),
    };
    super::write(stream, &answer).await
}
/// Accept a machine again, with a new certificate that only it can pick up.
pub(crate) async fn let_back(hub: &Shared, approval: &Operation) -> Result<()> {
    let issuer = hub.lock().map_err(|_| ERROR)?.issuer();
    let minted = issuer
        .mint_async(approval.node.clone())
        .await
        .map_err(|_| "The hub could not make a new certificate. Nothing changed. Try again.")?;
    hub.lock()
        .map_err(|_| ERROR)?
        .admit(approval, &minted)
        .map_err(|_| "The machine no longer asks this. Turn it on, wait a minute and try again.")
}
impl Hub {
    /// The certificate that a machine let back in had then, and the new one it has not used yet.
    pub(super) fn picks_up(&self, fingerprint: &str) -> Result<Option<(Vec<u8>, Credential)>> {
        self.db
            .query_row(
                "SELECT certificate,credential FROM let_back WHERE fingerprint=?1",
                [fingerprint],
                |r| Ok((r.get(0)?, Zeroizing::new(r.get(1)?))),
            )
            .optional()
            .map_err(|_| ERROR)
    }
    /// Note that a machine wants to come back, unless the owner approved exactly this.
    fn asks(&mut self, certificate: &[u8], question: Question) -> Result<Option<Credential>> {
        let leaf = member_leaf(certificate).map_err(|_| ERROR)?;
        let fingerprint = identity::digest_hex(&question.node_key);
        if question.node_key.len() != 32
            || leaf.node_id != format!("node-{}", &fingerprint[..58])
            || leaf.expires > now().cast_signed() && self.principal(certificate).is_some()
        {
            return Err(ERROR); // The ordinary listener serves machines that belong here.
        }
        let mut member = self.member(&leaf.node_id).map(|(_, pinned)| pinned);
        if let Some((shown, credential)) = self.picks_up(&fingerprint)? {
            let new = member_leaf(member.as_ref().ok_or(ERROR)?).map_err(|_| ERROR)?;
            if shown == certificate && new.expires > now().cast_signed() {
                return Ok(Some(credential)); // Again if it did not arrive the first time.
            }
            member = Some(shown);
        }
        // As with renewal, only a machine's newest certificate counts: a copy of an older one
        // must not take the machine's place, also not after the owner removed it.
        let time = now();
        self.asking.retain(|_, a| a.seen + REMEMBERED > time);
        let removed = self.db.query_row(
            "SELECT client FROM removed WHERE fingerprint=?1",
            [&fingerprint],
            |r| r.get(0),
        );
        let known = [
            self.asking
                .get(&leaf.node_id)
                .map(|a| a.certificate.clone()),
            member,
            removed.optional().map_err(|_| ERROR)?,
        ];
        for known in known.into_iter().flatten() {
            if member_leaf(&known).map_err(|_| ERROR)?.issued > leaf.issued {
                return Err(ERROR);
            }
        }
        let fact = |text: String| {
            let clean = text.chars().filter(|c| !c.is_control()).take(256);
            let clean = clean.collect::<String>().trim().to_owned();
            if clean.is_empty() {
                "unknown".into()
            } else {
                clean
            }
        };
        let asking = Asking {
            machine: Machine {
                fingerprint,
                public_key: question.node_key,
                address: question.address,
                state: "Delivered".into(),
                model: fact(question.model),
                disk_serial: fact(question.disk_serial),
                name: hostname(&question.name)?,
            },
            certificate: certificate.to_vec(),
            seen: time,
        };
        self.asking.insert(leaf.node_id, asking);
        Ok(None)
    }
    /// Machines that ask now and wait for the owner, with their names.
    pub(crate) fn returning(&self) -> impl Iterator<Item = (&str, String)> {
        self.asking
            .iter()
            .filter(|(_, a)| a.seen + PRESENT > now())
            .map(|(id, a)| (id.as_str(), a.machine.name.clone()))
    }
    /// What the owner approves: exactly the certificate the machine showed, and what it says
    /// about itself, so that they can tell whether it is theirs.
    pub(crate) fn returning_as(&self, node_id: &str) -> Option<BTreeMap<String, String>> {
        self.returning().find(|(id, _)| *id == node_id)?;
        let asking = self.asking.get(node_id)?;
        // A member keeps the name it has here.
        let name = "SELECT json_extract(record,'$.name') FROM machines WHERE fingerprint=?1 AND client IS NOT NULL";
        let name = self
            .db
            .query_row(name, [&asking.machine.fingerprint], |r| r.get(0))
            .optional()
            .ok()?;
        Some(BTreeMap::from([
            (
                "name".into(),
                name.unwrap_or_else(|| asking.machine.name.clone()),
            ),
            (
                "certificate".into(),
                identity::digest_hex(&asking.certificate),
            ),
            ("model".into(), asking.machine.model.clone()),
            ("disk_serial".into(), asking.machine.disk_serial.clone()),
        ]))
    }
    /// The name of another member that this machine would clash with.
    pub(crate) fn name_taken(&self, node_id: &str) -> Result<Option<String>> {
        let members = self.enrolled()?;
        if members.iter().any(|member| member == node_id) {
            return Ok(None); // It still has its own name here.
        }
        let name = &self.asking.get(node_id).ok_or(ERROR)?.machine.name;
        let clashes = |machine: &Machine| {
            members.contains(&format!("node-{}", &machine.fingerprint[..58]))
                && hostname(&machine.name).ok().as_ref() == Some(name)
        };
        Ok(self.list()?.into_iter().find(clashes).map(|m| m.name))
    }
    /// Only the new certificate counts from here on, not even the one that the machine showed.
    fn admit(&mut self, approval: &Operation, minted: &Value) -> Result<()> {
        let node = approval.node.as_str();
        if self.returning_as(node).as_ref() != Some(&approval.parameters)
            || self.name_taken(node)?.is_some()
        {
            return Err(ERROR);
        }
        let member = self.member(node).is_some();
        let Asking {
            machine,
            certificate,
            ..
        } = self.asking.get(node).ok_or(ERROR)?;
        let client: Vec<u8> =
            serde_json::from_value(minted["client"].clone()).map_err(|_| ERROR)?;
        let credential = Zeroizing::new(serde_json::to_vec(minted).map_err(|_| ERROR)?);
        let tx = self.db.transaction().map_err(|_| ERROR)?;
        spend(&tx, approval)?;
        if !member {
            delete(&tx, &machine.fingerprint)?; // An unfinished adoption may have left something.
        }
        for table in ["adopted", "removed"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE fingerprint=?1"),
                [&machine.fingerprint],
            )
            .map_err(|_| ERROR)?;
        }
        tx.execute(
            "INSERT INTO machines(fingerprint,record,client) VALUES(?1,?2,?3) ON CONFLICT(fingerprint) DO UPDATE SET client=excluded.client",
            params![
                machine.fingerprint,
                serde_json::to_string(machine).map_err(|_| ERROR)?,
                client
            ],
        )
        .map_err(|_| ERROR)?;
        tx.execute(
            "INSERT OR REPLACE INTO let_back VALUES(?1,?2,?3)",
            params![machine.fingerprint, certificate, credential.as_slice()],
        )
        .map_err(|_| ERROR)?;
        tx.commit().map_err(|_| ERROR)?;
        let fingerprint = machine.fingerprint.clone();
        self.asking.remove(node);
        self.disconnect(&fingerprint);
        Ok(())
    }
}
