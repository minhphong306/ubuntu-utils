//! Suspend/idle inhibition over D-Bus.
//!
//! Two mechanisms are used together:
//! - `org.freedesktop.login1.Manager.Inhibit` with `what = "sleep"` in `block`
//!   mode, which holds back suspend/hibernate while the returned fd is open.
//! - `org.gnome.SessionManager.Inhibit` with the "session idle" flag, which
//!   keeps the screen from blanking and the session from going idle.

use zbus::zvariant::OwnedFd;

const APP_ID: &str = "ubuntu-utils";

/// GNOME SessionManager inhibit flags.
const INHIBIT_SUSPEND: u32 = 4;
const INHIBIT_IDLE: u32 = 8;

/// Holds active inhibitors. Dropping the sleep fd (or the process itself)
/// releases the suspend block automatically.
pub struct Inhibitors {
    gnome: Option<zbus::Connection>,
    sleep_fd: Option<OwnedFd>,
    gnome_cookie: Option<u32>,
}

impl Inhibitors {
    /// Acquire both inhibitors. Each one is attempted independently so a
    /// missing service (e.g. GNOME SessionManager on another DE) does not
    /// prevent the other from working.
    pub async fn acquire() -> Self {
        let mut this = Self {
            gnome: None,
            sleep_fd: None,
            gnome_cookie: None,
        };

        match zbus::Connection::system().await {
            Ok(system) => {
                match system
                    .call_method(
                        Some("org.freedesktop.login1"),
                        "/org/freedesktop/login1",
                        Some("org.freedesktop.login1.Manager"),
                        "Inhibit",
                        &("sleep", APP_ID, "Keep awake is enabled", "block"),
                    )
                    .await
                {
                    Ok(reply) => match reply.body().deserialize::<OwnedFd>() {
                        Ok(fd) => this.sleep_fd = Some(fd),
                        Err(err) => eprintln!("ubuntu-utils: login1 Inhibit reply: {err}"),
                    },
                    Err(err) => eprintln!("ubuntu-utils: login1 Inhibit failed: {err}"),
                }
            }
            Err(err) => eprintln!("ubuntu-utils: system bus unavailable: {err}"),
        }

        match zbus::Connection::session().await {
            Ok(session) => {
                match session
                    .call_method(
                        Some("org.gnome.SessionManager"),
                        "/org/gnome/SessionManager",
                        Some("org.gnome.SessionManager"),
                        "Inhibit",
                        &(
                            APP_ID,
                            0u32,
                            "Keep awake is enabled",
                            INHIBIT_SUSPEND | INHIBIT_IDLE,
                        ),
                    )
                    .await
                {
                    Ok(reply) => match reply.body().deserialize::<u32>() {
                        Ok(cookie) => {
                            this.gnome_cookie = Some(cookie);
                            this.gnome = Some(session);
                        }
                        Err(err) => eprintln!("ubuntu-utils: GNOME Inhibit reply: {err}"),
                    },
                    Err(err) => eprintln!("ubuntu-utils: GNOME Inhibit failed: {err}"),
                }
            }
            Err(err) => eprintln!("ubuntu-utils: session bus unavailable: {err}"),
        }

        this
    }

    /// Release every held inhibitor.
    pub async fn release(&mut self) {
        // Closing the fd releases the login1 block inhibitor.
        self.sleep_fd = None;
        if let (Some(conn), Some(cookie)) = (&self.gnome, self.gnome_cookie.take()) {
            let result = conn
                .call_method(
                    Some("org.gnome.SessionManager"),
                    "/org/gnome/SessionManager",
                    Some("org.gnome.SessionManager"),
                    "Uninhibit",
                    &(cookie,),
                )
                .await;
            if let Err(err) = result {
                eprintln!("ubuntu-utils: GNOME Uninhibit failed: {err}");
            }
        }
        self.gnome = None;
    }

    pub fn is_held(&self) -> bool {
        self.sleep_fd.is_some() || self.gnome_cookie.is_some()
    }
}
