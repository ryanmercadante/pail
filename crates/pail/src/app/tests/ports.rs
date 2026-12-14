//! The detail card's Ports: listing a sandbox's ports, publishing and unpublishing one.

use super::*;
use std::collections::BTreeMap;

/// Ports by sandbox, as a fake sbx keeps them, with every publish and unpublish it was asked for.
struct Fake {
    ports: BTreeMap<String, Vec<Port>>,
    asked: Vec<String>,
    /// What the next publish fails with, if anything.
    refuse: Option<String>,
}

/// A backend whose sbx keeps ports in `fake`. One per test, since tests run at once.
macro_rules! fake_backend {
    ($fake:ident) => {{
        static $fake: Mutex<Fake> = Mutex::new(Fake {
            ports: BTreeMap::new(),
            asked: Vec::new(),
            refuse: None,
        });
        fn ports(_: &Path, name: &str) -> Result<Vec<Port>, String> {
            Ok($fake
                .lock()
                .unwrap()
                .ports
                .get(name)
                .cloned()
                .unwrap_or_default())
        }
        fn publish(_: &Path, name: &str, spec: &str) -> Result<(), String> {
            let mut fake = $fake.lock().unwrap();
            fake.asked.push(format!("publish {name} {spec}"));
            if let Some(why) = fake.refuse.take() {
                return Err(why);
            }
            let (host, sandbox) = spec.split_once(':').unwrap();
            fake.ports.entry(name.into()).or_default().push(Port {
                host_ip: "127.0.0.1".into(),
                host_port: Some(host.parse().unwrap()),
                sandbox_port: sandbox.parse().unwrap(),
                protocol: "tcp4".into(),
                inactive: false,
            });
            Ok(())
        }
        fn unpublish(_: &Path, name: &str, port: &Port) -> Result<(), String> {
            let mut fake = $fake.lock().unwrap();
            fake.asked.push(format!("unpublish {name} {}", port.spec()));
            if let Some(list) = fake.ports.get_mut(name) {
                list.retain(|p| p != port)
            }
            Ok(())
        }
        (
            &$fake,
            Backend {
                ports,
                publish,
                unpublish,
                ..offline()
            },
        )
    }};
}

/// The app with the samples listed and the selected sandbox's ports in.
fn with_ports(backend: Backend) -> Runtime<State> {
    let mut rt = launch_with((900.0, 700.0), backend);
    wait_until(&mut rt, |s| loaded(s) && ports_in(s));
    rt
}

/// The selected sandbox's ports have been listed.
fn ports_in(s: &State) -> bool {
    s.selected
        .as_deref()
        .is_some_and(|name| s.ports.get(name).is_some())
}

/// Types `port` in the Ports field.
fn type_port(rt: &mut Runtime<State>, port: &str) {
    click(rt, "add-port");
    click(rt, "detail-port-input");
    rt.paste(port);
    settle(rt);
}

fn publish_and_wait(rt: &mut Runtime<State>) {
    click(rt, "detail-port-publish");
    wait_until(rt, |s| s.port_busy.is_none() && ports_in(s));
}

#[test]
fn publishes_a_typed_port_at_the_same_mac_port_and_opens_it() {
    let (fake, backend) = fake_backend!(FAKE);
    let mut rt = with_ports(backend);
    assert_eq!(
        text_of(&rt, "detail-ports-none").as_deref(),
        Some("No published ports.")
    );

    type_port(&mut rt, "3000");
    publish_and_wait(&mut rt);
    assert_eq!(
        fake.lock().unwrap().asked,
        [format!("publish {LONG_NAME} 3000:3000")]
    );
    assert_eq!(
        text_of(&rt, "detail-port-0/address").as_deref(),
        Some("localhost:3000")
    );
    assert_eq!(
        text_of(&rt, "detail-port-0/what").as_deref(),
        Some("→ 3000")
    );
    assert_eq!(
        rt.state.port_entry.text, "",
        "the field empties once it's done"
    );

    // Another Mac port, with Return.
    type_port(&mut rt, "8080:5173");
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, |s| s.port_busy.is_none() && ports_in(s));
    assert_eq!(
        text_of(&rt, "detail-port-1/address").as_deref(),
        Some("localhost:8080")
    );

    click(&mut rt, "detail-port-open-1");
    assert_eq!(rt.take_url_requests(), ["http://localhost:8080/"]);
}

#[test]
fn unpublishes_only_the_port_pressed() {
    let (fake, backend) = fake_backend!(FAKE);
    fake.lock()
        .unwrap()
        .ports
        .insert(LONG_NAME.into(), sandbox::sample_ports(LONG_NAME));
    let mut rt = with_ports(backend);
    assert!(rt.find("detail-port-1").is_some());

    click(&mut rt, "detail-port-unpublish-0");
    assert!(fake.lock().unwrap().asked.is_empty());
    click(&mut rt, "network-cancel");
    assert!(rt.find("confirm-unpublish").is_none());
    click(&mut rt, "detail-port-unpublish-0");
    click(&mut rt, "confirm-unpublish");
    wait_until(&mut rt, |s| s.port_busy.is_none() && ports_in(s));
    assert_eq!(
        fake.lock().unwrap().asked,
        [format!("unpublish {LONG_NAME} 127.0.0.1:3000:3000/tcp4")]
    );
    assert_eq!(
        text_of(&rt, "detail-port-0/address").as_deref(),
        Some("localhost:8080")
    );
    assert!(rt.find("detail-port-1").is_none());
}

#[test]
fn a_stopped_sandbox_lists_its_ports_inactive_and_only_unpublishes() {
    let (fake, backend) = fake_backend!(FAKE);
    fake.lock()
        .unwrap()
        .ports
        .insert("codex-pail".into(), sandbox::sample_ports("codex-pail"));
    let mut rt = with_ports(backend);
    click(&mut rt, "codex-pail");
    wait_until(&mut rt, ports_in);

    assert_eq!(
        text_of(&rt, "detail-port-0/what").as_deref(),
        Some("→ 3000 · inactive until it starts")
    );
    assert!(
        rt.find("detail-port-open-0").is_none(),
        "nothing answers until it starts"
    );
    assert!(
        rt.find("detail-port-input").is_none(),
        "publishing would start it"
    );
    assert_eq!(
        text_of(&rt, "detail-ports-stopped").as_deref(),
        Some("Open the sandbox to publish a port.")
    );
    rt.update(publish_port);
    settle(&mut rt);
    assert!(fake.lock().unwrap().asked.is_empty());

    click(&mut rt, "detail-port-unpublish-0");
    click(&mut rt, "confirm-unpublish");
    wait_until(&mut rt, |s| s.port_busy.is_none() && ports_in(s));
    assert_eq!(
        fake.lock().unwrap().asked,
        ["unpublish codex-pail 127.0.0.1:3000:3000/tcp4"]
    );
    assert_eq!(
        text_of(&rt, "detail-ports-none").as_deref(),
        Some("No published ports.")
    );
}

/// sbx can only unpublish a stopped sandbox's port with no Mac port by its sandbox port, which
/// takes every binding of it: so not while another is there.
#[test]
fn a_port_with_no_mac_port_isnt_unpublished_with_others_of_its_sandbox_port() {
    let (fake, backend) = fake_backend!(FAKE);
    let port = |host_port| Port {
        host_ip: "127.0.0.1".into(),
        host_port,
        sandbox_port: 4000,
        protocol: "tcp4".into(),
        inactive: true,
    };
    fake.lock()
        .unwrap()
        .ports
        .insert("codex-pail".into(), vec![port(None), port(Some(4001))]);
    let mut rt = with_ports(backend);
    click(&mut rt, "codex-pail");
    wait_until(&mut rt, ports_in);

    click(&mut rt, "detail-port-unpublish-0");
    settle(&mut rt);
    assert!(rt.state.port_busy.is_none());
    assert!(fake.lock().unwrap().asked.is_empty(), "it'd take 4001 too");

    click(&mut rt, "detail-port-unpublish-1");
    click(&mut rt, "confirm-unpublish");
    wait_until(&mut rt, |s| s.port_busy.is_none() && ports_in(s));
    click(&mut rt, "detail-port-unpublish-0");
    click(&mut rt, "confirm-unpublish");
    wait_until(&mut rt, |s| s.port_busy.is_none() && ports_in(s));
    assert_eq!(
        fake.lock().unwrap().asked,
        [
            "unpublish codex-pail 127.0.0.1:4001:4000/tcp4",
            "unpublish codex-pail 4000/tcp4"
        ],
        "alone, it goes"
    );
    assert_eq!(
        text_of(&rt, "detail-ports-none").as_deref(),
        Some("No published ports.")
    );
}

/// Publishing starts a stopped sandbox, so it waits out a Stop under way rather than undo it.
#[test]
fn no_publishing_while_the_sandbox_stops() {
    static HOLD: Mutex<()> = Mutex::new(());
    fn stop(_: &Path, _: &str) -> Result<(), String> {
        drop(HOLD.lock());
        Ok(())
    }
    let (fake, backend) = fake_backend!(FAKE);
    let mut rt = with_ports(Backend { stop, ..backend });
    type_port(&mut rt, "3000");
    click(&mut rt, "network-cancel");

    let hold = HOLD.lock().unwrap();
    click(&mut rt, "detail-stop");
    assert!(rt.state.stopping.contains(LONG_NAME));
    assert!(rt.find("detail-port-input").is_none());
    assert_eq!(
        text_of(&rt, "detail-ports-stopped").as_deref(),
        Some("Open the sandbox to publish a port.")
    );
    rt.update(publish_port);
    settle(&mut rt);
    assert!(fake.lock().unwrap().asked.is_empty(), "sbx was never asked");
    drop(hold);
    wait_until(&mut rt, |s| s.stopping.is_empty());
}

#[test]
fn says_when_whats_typed_isnt_a_port_or_sbx_refuses_it() {
    let (fake, backend) = fake_backend!(FAKE);
    let mut rt = with_ports(backend);

    type_port(&mut rt, "web");
    assert_eq!(
        text_of(&rt, "detail-ports-error").as_deref(),
        Some(crate::ui::ports::NOT_A_PORT)
    );
    rt.update(publish_port);
    settle(&mut rt);
    assert!(fake.lock().unwrap().asked.is_empty(), "nothing goes to sbx");

    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.port_entry.text, "", "Esc clears the field");
    fake.lock().unwrap().refuse = Some("error: host port 3000 is already in use".into());
    type_port(&mut rt, "3000");
    publish_and_wait(&mut rt);
    assert_eq!(
        text_of(&rt, "detail-ports-error").as_deref(),
        Some("error: host port 3000 is already in use")
    );
    assert_eq!(
        rt.state.port_entry.text, "3000",
        "kept, to fix and try again"
    );

    click(&mut rt, "network-cancel");
    // Another sandbox starts afresh.
    click(&mut rt, "codex-pail");
    wait_until(&mut rt, ports_in);
    assert!(rt.find("detail-ports-error").is_none());
    assert_eq!(rt.state.port_entry.text, "");
}

#[test]
fn each_sandbox_shows_its_own_ports() {
    let (fake, backend) = fake_backend!(FAKE);
    fake.lock()
        .unwrap()
        .ports
        .insert(LONG_NAME.into(), sandbox::sample_ports(LONG_NAME));
    let mut rt = with_ports(backend);
    assert!(rt.find("detail-port-1").is_some());

    click(&mut rt, "codex-pail");
    assert!(
        rt.find("detail-port-0").is_none(),
        "not the last sandbox's ports while its own are asked for"
    );
    wait_until(&mut rt, ports_in);
    assert_eq!(
        text_of(&rt, "detail-ports-none").as_deref(),
        Some("No published ports.")
    );
}

/// A `sbx port ls` slower than the list's refresh still answers, rather than be replaced by each
/// refresh, and what's typed meanwhile stays.
#[test]
fn a_slow_port_listing_answers_and_keeps_whats_typed() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static HOLD: Mutex<()> = Mutex::new(());
    fn ports(_: &Path, name: &str) -> Result<Vec<Port>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        drop(HOLD.lock());
        Ok(sandbox::sample_ports(name))
    }
    let hold = HOLD.lock().unwrap();
    let mut rt = launch_with((900.0, 700.0), Backend { ports, ..offline() });
    wait_until(&mut rt, |s| loaded(s) && CALLS.load(Ordering::SeqCst) == 1);
    assert_eq!(
        text_of(&rt, "detail-ports-checking").as_deref(),
        Some("Checking…")
    );
    type_port(&mut rt, "3000");
    for _ in 0..3 {
        rt.update(|s, _| refresh(s));
        wait_until(&mut rt, |s| !s.listing);
    }
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        1,
        "the listing out is left to answer"
    );
    assert_eq!(rt.state.port_entry.text, "3000");

    drop(hold);
    wait_until(&mut rt, ports_in);
    assert!(rt.find("detail-port-0").is_some());
    assert_eq!(rt.state.port_entry.text, "3000", "what's typed stays");
}

#[test]
fn publish_dismisses_if_a_refresh_replaces_or_stops_the_sandbox() {
    let (fake, backend) = fake_backend!(FAKE);
    let changes: [fn(&mut Sandbox); 3] = [
        |sb| sb.created_at = "replacement".into(),
        |sb| sb.id = "new-id".into(),
        |sb| sb.status = "stopped".into(),
    ];
    for change in changes {
        let mut rt = with_ports(backend);
        type_port(&mut rt, "443");
        let mut list = samples();
        change(&mut list[0]);
        rt.update(|s, _| {
            listed(s, (s.listings.current(), Ok(list)));
        });
        settle(&mut rt);
        assert!(rt.find("detail-port-publish").is_none());
        assert!(rt.state.port_entry.text.is_empty());
        assert!(fake.lock().unwrap().asked.is_empty());
    }
}
