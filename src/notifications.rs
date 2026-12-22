//! Windows' notifications, read through `UserNotificationListener`, for the
//! notification panel and the dots on dock icons. Needs the user to allow
//! notification access; without it the list stays empty.

use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use windows::{
    UI::Notifications::{
        KnownNotificationBindings, NotificationKinds,
        Management::{UserNotificationListener, UserNotificationListenerAccessStatus},
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub allowed: bool,
}

pub struct Notifications {
    pub state: Arc<Mutex<Snapshot>>,
}

fn read(listener: &UserNotificationListener) -> Vec<Item> {
    let Some(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).ok().and_then(|o| o.join().ok()) else {
        return Vec::new();
    };
    let generic = KnownNotificationBindings::ToastGeneric().ok();
    let mut items = Vec::new();
    for n in list {
        let id = n.Id().unwrap_or(0);
        let app = n
            .AppInfo()
            .and_then(|a| a.DisplayInfo())
            .and_then(|d| d.DisplayName())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let mut texts: Vec<String> = Vec::new();
        if let (Some(g), Ok(visual)) = (&generic, n.Notification().and_then(|x| x.Visual()))
            && let Ok(binding) = visual.GetBinding(g)
            && let Ok(elements) = binding.GetTextElements()
        {
            texts = elements.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string()).collect();
        }
        let mut texts = texts.into_iter();
        items.push(Item { id, app, title: texts.next().unwrap_or_default(), body: texts.collect::<Vec<_>>().join("\n") });
    }
    items.reverse(); // newest first
    items
}

impl Notifications {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let shared = state.clone();
        let _ = thread::Builder::new().name("monet-notifications".into()).spawn(move || {
            // SAFETY: first COM initialisation on this thread.
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            let Ok(listener) = UserNotificationListener::Current() else { return };
            let mut asked = false;
            loop {
                let mut status = listener.GetAccessStatus().unwrap_or(UserNotificationListenerAccessStatus::Unspecified);
                if status != UserNotificationListenerAccessStatus::Allowed && !asked {
                    asked = true;
                    status = listener.RequestAccessAsync().ok().and_then(|o| o.join().ok()).unwrap_or(status);
                }
                let allowed = status == UserNotificationListenerAccessStatus::Allowed;
                let items = if allowed { read(&listener) } else { Vec::new() };
                if let Ok(mut s) = shared.lock()
                    && (s.items != items || s.allowed != allowed)
                {
                    s.items = items;
                    s.allowed = allowed;
                    drop(s);
                    wake();
                }
                thread::sleep(Duration::from_secs(2));
            }
        });
        Self { state }
    }

    pub fn dismiss(&self, id: u32) {
        let done = UserNotificationListener::Current().and_then(|l| l.RemoveNotification(id));
        crate::ui::debug_log(&format!("dismiss {id}: {done:?}"));
    }

    /// Clears every notification: the bulk call, then each id on its own in
    /// case the bulk call fails. A dry run only logs, so tests can press the
    /// button without losing anything.
    pub fn clear(&self, ids: &[u32]) {
        if std::env::var_os("MONET_DRYRUN").is_some() {
            crate::ui::debug_log(&format!("clear all (dry run): {} notifications", ids.len()));
            return;
        }
        let Ok(listener) = UserNotificationListener::Current() else { return };
        let done = listener.ClearNotifications();
        crate::ui::debug_log(&format!("clear all: {done:?}"));
        for id in ids {
            let _ = listener.RemoveNotification(*id);
        }
    }
}
