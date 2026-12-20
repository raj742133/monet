//! The YouTube Music library (liked songs, playlists, history) on a worker
//! thread, so sign-in and loading never block the UI.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
};

use crate::ytm::{self, Track};

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub enum Status {
    #[default]
    Unknown,
    Loading,
    SignedOut,
    Ready,
    Failed(String),
}

#[derive(Clone, Default)]
pub struct State {
    pub status: Status,
    pub lib: ytm::Library,
    /// An opened playlist: id, name, tracks (empty while loading).
    pub open: Option<(String, String, Vec<Track>)>,
    /// The cookies file just imported, which the user may delete.
    pub imported: Option<PathBuf>,
}

pub enum Cmd {
    Load,
    Import(PathBuf),
    SignOut,
    /// Google sign-in in a browser window (wired up in `signin`).
    SignIn,
    Open(String, String),
    Close,
}

pub struct Library {
    pub state: Arc<Mutex<State>>,
    tx: mpsc::Sender<Cmd>,
}

impl Library {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = mpsc::channel::<Cmd>();
        let st = state.clone();
        let _ = thread::Builder::new().name("monet-library".into()).spawn(move || {
            let set = |f: &dyn Fn(&mut State)| {
                if let Ok(mut s) = st.lock() {
                    f(&mut s);
                }
            };
            for cmd in rx {
                match cmd {
                    Cmd::Load => {
                        set(&|s| s.status = Status::Loading);
                        let r = ytm::library();
                        set(&|s| match &r {
                            Ok(lib) => {
                                s.lib = lib.clone();
                                s.status = Status::Ready;
                            }
                            Err(e) if e == "signed out" => s.status = Status::SignedOut,
                            Err(e) => s.status = Status::Failed(e.clone()),
                        });
                    }
                    Cmd::Import(path) => {
                        set(&|s| s.status = Status::Loading);
                        // The file's contents never leave this process except to YouTube.
                        let r = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| ytm::import_cookies(&t));
                        match r {
                            Ok(()) => {
                                set(&|s| s.imported = Some(path.clone()));
                                let lib = ytm::library();
                                crate::signin::log(&format!("library: {}", match &lib { Ok(l) => format!("ok, {} liked", l.liked.len()), Err(e) => e.clone() }));
                                set(&|s| match &lib {
                                    Ok(l) => {
                                        s.lib = l.clone();
                                        s.status = Status::Ready;
                                    }
                                    Err(e) if e == "signed out" => s.status = Status::Failed("Those cookies didn't sign in. Export them again from a signed-in music.youtube.com tab.".into()),
                                    Err(e) => s.status = Status::Failed(e.clone()),
                                });
                            }
                            Err(e) => set(&|s| s.status = Status::Failed(format!("Couldn't read the cookies file: {e}"))),
                        }
                    }
                    Cmd::SignIn => {
                        set(&|s| s.status = Status::Loading);
                        let r = crate::signin::run();
                        match r {
                            Ok(()) => {
                                let lib = ytm::library();
                                set(&|s| match &lib {
                                    Ok(l) => {
                                        s.lib = l.clone();
                                        s.status = Status::Ready;
                                    }
                                    Err(e) => s.status = Status::Failed(e.clone()),
                                });
                            }
                            Err(e) => {
                                crate::signin::log(&format!("sign-in failed: {e}"));
                                set(&|s| s.status = Status::Failed(e.clone()))
                            }
                        }
                    }
                    Cmd::SignOut => {
                        ytm::sign_out();
                        set(&|s| {
                            *s = State { status: Status::SignedOut, ..Default::default() };
                        });
                    }
                    Cmd::Open(id, name) => {
                        set(&|s| s.open = Some((id.clone(), name.clone(), Vec::new())));
                        let tracks = ytm::playlist(&id);
                        set(&|s| {
                            if s.open.as_ref().is_some_and(|o| o.0 == id) {
                                s.open = Some((id.clone(), name.clone(), tracks.clone()));
                            }
                        });
                    }
                    Cmd::Close => set(&|s| s.open = None),
                }
                wake();
            }
        });
        Self { state, tx }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }
}
