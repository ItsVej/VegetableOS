//! Node bootstrap and (in later tasks) workspace management.
mod admission;
mod approve;
mod bootstrap;
mod browser_desktop;
mod browser_shell;
mod changes_runtime;
mod changes_vm;
mod control;
mod dashboard_console;
mod export;
mod fleet_mcp;
mod guest_mcp;
mod hub_watch;
mod incus;
mod init;
mod instructions;
mod join;
mod ledger;
mod metrics;
mod model_login;
mod monitoring;
mod net;
mod owner_recovery;
mod panic;
mod peer_ssh;
mod pool;
mod recovery;
mod repository_storage;
mod snapshot;
mod start_work;
mod t3_access;
mod t3_connect;
mod t3_login;
mod t3_runtime;
mod task_token;
mod telemetry;
mod template;
mod trial;
mod updates;
mod vsock;
mod windows_context;
mod windows_delete;
mod windows_setup;
mod windows_workspace;
mod workspace;
mod workspace_access;
mod workspace_clis;
mod workspace_delete;
mod workspace_network;
mod workspace_return;
mod workspace_ssh;

#[allow(clippy::too_many_lines)] // Keep the closed CLI dispatch together.
fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let result = if args
        .first()
        .is_some_and(|v| v == "owner-user" || v == "owner-ssh-policy")
    {
        owner_command(&args)
    } else if args == ["workspace-access-audit"] {
        workspace_access::print_audit()
    } else if args == ["peer-ssh-relay"] {
        peer_ssh::serve()
    } else if let [command, name] = args.as_slice()
        && command == "windows-ssh"
    {
        windows_context::ssh_proxy(name)
    } else if args == ["t3-login-server"] {
        t3_login::serve()
    } else if args == ["model-hub-addresses"] {
        telemetry::known_hub_addresses()
            .map(|addresses| println!("{}", serde_json::json!(addresses)))
    } else if args == ["model-relay-setup"] {
        start_work::remote_model_setup()
    } else if args == ["model-login-server"] {
        model_login::serve()
    } else if args == ["dashboard-console"] {
        dashboard_console::read().map(|text| println!("{text}"))
    } else if args == ["owner-bootstrap"] {
        bootstrap::run()
    } else if let [command, key] = args.as_slice()
        && command == "recovery-key"
    {
        recovery::set_key(key)
    } else if args == ["join-stick"] {
        join::invite()
    } else if args == ["update-trial"] {
        trial::arm()
    } else if args == ["update-health"] {
        updates::health()
    } else if args == ["update-resume"] {
        updates::resume()
    } else if let [command, name] = args.as_slice()
        && command == "workspace-return"
    {
        workspace_return::run(name)
    } else if let [verb, action] = args.as_slice()
        && verb == "update-worker"
    {
        updates::worker(action)
    } else if args == ["activate"] {
        veg_node::activation::run()
    } else if args == ["fleet-agent"] {
        telemetry::serve()
    } else if args == ["adopt-fleet"] {
        veg_node::adopt::fleet::run().map_err(str::to_owned)
    } else if args.first().is_some_and(|s| s == "adopt") {
        match args.as_slice() {
            [_, address] => address
                .parse()
                .map_err(|_| "invalid adoption address".to_owned())
                .and_then(|address| {
                    veg_node::adopt::serve(
                        std::path::Path::new("/var/lib/vegetableos/authorization"),
                        "local",
                        address,
                    )
                    .map_err(str::to_owned)
                }),
            _ => Err("usage: veg-node adopt LAN_IP:4761".into()),
        }
    } else if args.first().is_some_and(|s| s == "recipe-stage") {
        veg_node::recipe::stage(&args[1..])
    } else if let [command, name] = args.as_slice()
        && command == "windows-setup-watch"
    {
        windows_setup::watch(name)
    } else if args == ["workspace-forwarding"] {
        if init::effective_uid().is_ok_and(|uid| uid.trim() == "0") {
            workspace_network::forwarding().map(|(workspace, uplink)| {
                println!("{} {}", u8::from(workspace), u8::from(uplink));
            })
        } else {
            Err("workspace forwarding requires effective uid 0".into())
        }
    } else if args == ["incus-boot"] {
        net::incus_boot()
    } else if args == ["incus-stop"] {
        net::incus_stop()
    } else if args == ["incus-fence"] {
        net::incus_fence()
    } else if let [command, name] = args.as_slice()
        && command == "incus-guest-restart-check"
    {
        if init::effective_uid().is_ok_and(|uid| uid.trim() == "0") {
            windows_workspace::guest_restart_check(name)
        } else {
            Err("Incus guest restart check requires effective uid 0".into())
        }
    } else if args == ["monitoring"] {
        monitoring::run()
    } else if args == ["tenant-socket"] {
        metrics::serve()
    } else if args.first().is_some_and(|s| s == "tenant") {
        metrics::run(&args[1..])
    } else if args == ["ledger", "migrate"] {
        ledger::migrate(
            std::path::Path::new(veg_common::ledger::DEFAULT_PATH),
            (0, 0),
        )
    } else if args.first().is_some_and(|s| s == "ledger") {
        export::run(&args[1..])
    } else if args.first().is_some_and(|s| s == "approve") {
        approve::run(&args[1..])
    } else if args == ["fleet-start-stdin"] {
        fleet_mcp::start_from_stdin().map(|v| println!("{v}"))
    } else if args == ["instructions-stdin"] {
        instructions::from_stdin().map(|v| println!("{v}"))
    } else if args.first().is_some_and(|s| s == "control") {
        if args == ["control", "socket"] {
            control::serve()
        } else if let [_, command, output] = args.as_slice()
            && command == "generate"
        {
            control::generate(std::path::Path::new(output))
        } else {
            control::dispatch_relay(&args[1..]).map(|v| println!("{v}"))
        }
    } else if args.first().is_some_and(|s| s == "pool") {
        pool::run(&args[1..])
    } else if args == ["template", "ensure"] {
        template::ensure()
    } else if let [verb, action, directory] = args.as_slice()
        && verb == "template"
        && action == "import"
    {
        template::import(std::path::Path::new(directory))
    } else if args.first().is_some_and(|s| s == "workspace") {
        workspace::run(&args[1..])
    } else {
        init::run(&args)
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("veg-node: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn owner_command(args: &[String]) -> Result<(), String> {
    let run = &mut |cmd: &str, argv: &[&str]| {
        workspace::command(cmd, argv, None)
            .map(|_| ())
            .map_err(|_| "owner command failed")
    };
    if init::effective_uid().is_ok_and(|s| s.trim() == "0") {
        match args {
            [verb, name] if verb == "owner-user" => {
                veg_common::owner_user::migrate(std::path::Path::new("/"), name, run)
                    .map_err(str::to_owned)
                    .and_then(|()| t3_access::refresh_owner_keys())
            }
            [verb] if verb == "owner-ssh-policy" => {
                veg_common::owner_user::configure_ssh(std::path::Path::new("/"), run)
                    .map_err(str::to_owned)
            }
            _ => Err("usage: veg-node owner-user <name>".into()),
        }
    } else {
        Err("owner-user requires root".into())
    }
}
