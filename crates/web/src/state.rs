use geode_shared::*;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

#[derive(Clone, Debug, PartialEq)]
pub enum ActiveModal {
    None,
    NewFolder,
    NewDrive,
    Rename(FileNode),
    Move(FileNode),
    TrashConfirm(FileNode),
    PurgeConfirm(FileNode),
    Share(FileNode),
    Preview(FileNode),
    Office(FileNode),
    Webdav,
    Admin,
}

#[derive(Clone, Copy)]
pub struct AppCtx {
    pub user: RwSignal<Option<UserInfo>>,
    pub cfg: RwSignal<Option<PublicConfigResp>>,
    pub view: RwSignal<String>,
    pub parent_id: RwSignal<Option<String>>,
    pub drive_id: RwSignal<Option<String>>,
    pub breadcrumbs: RwSignal<Vec<Breadcrumb>>,
    pub items: RwSignal<Vec<FileNode>>,
    pub drives: RwSignal<Vec<SharedDrive>>,
    pub quota: RwSignal<QuotaInfo>,
    pub search_q: RwSignal<String>,
    pub kind_filter: RwSignal<String>,
    pub sort_by: RwSignal<String>,
    pub sort_desc: RwSignal<bool>,
    pub grid_mode: RwSignal<bool>,
    pub selected: RwSignal<Option<FileNode>>,
    pub inspector_open: RwSignal<bool>,
    pub modal: RwSignal<ActiveModal>,
    pub toast: RwSignal<Option<String>>,
    pub upload_status: RwSignal<Option<String>>,
    pub refresh_tick: RwSignal<u32>,
}

impl AppCtx {
    pub fn new() -> Self {
        Self {
            user: RwSignal::new(None),
            cfg: RwSignal::new(None),
            view: RwSignal::new("mydrive".into()),
            parent_id: RwSignal::new(None),
            drive_id: RwSignal::new(None),
            breadcrumbs: RwSignal::new(vec![]),
            items: RwSignal::new(vec![]),
            drives: RwSignal::new(vec![]),
            quota: RwSignal::new(QuotaInfo {
                used_bytes: 0,
                quota_bytes: 15 * 1024 * 1024 * 1024,
                files_count: 0,
                folders_count: 0,
                trashed_bytes: 0,
            }),
            search_q: RwSignal::new(String::new()),
            kind_filter: RwSignal::new("all".into()),
            sort_by: RwSignal::new("name".into()),
            sort_desc: RwSignal::new(false),
            grid_mode: RwSignal::new(false),
            selected: RwSignal::new(None),
            inspector_open: RwSignal::new(false),
            modal: RwSignal::new(ActiveModal::None),
            toast: RwSignal::new(None),
            upload_status: RwSignal::new(None),
            refresh_tick: RwSignal::new(0),
        }
    }

    pub fn notify(&self, msg: impl Into<String>) {
        let t = self.toast;
        t.set(Some(msg.into()));
        let cur_tick = self.refresh_tick;
        spawn_local(async move {
            let _ = cur_tick;
            gloo_sleep_ms(3200).await;
            t.set(None);
        });
    }

    pub fn trigger_refresh(&self) {
        self.refresh_tick.update(|n| *n = n.wrapping_add(1));
    }

    pub fn reload_drives(&self) {
        let drives = self.drives;
        spawn_local(async move {
            if let Ok(list) = crate::api::get_json::<Vec<SharedDrive>>("/api/drives").await {
                drives.set(list);
            }
        });
    }

    pub fn reload_files(&self) {
        let q = self.search_q.get_untracked().trim().to_string();
        let kind = self.kind_filter.get_untracked();
        let view = self.view.get_untracked();
        let pid = self.parent_id.get_untracked();
        let did = self.drive_id.get_untracked();
        let sort = self.sort_by.get_untracked();
        let desc = self.sort_desc.get_untracked();
        let items = self.items;
        let crumbs = self.breadcrumbs;
        let quota = self.quota;
        let toast = self.toast;
        spawn_local(async move {
            if !q.is_empty() {
                let enc = js_sys::encode_uri_component(&q).as_string().unwrap_or(q);
                let url = format!("/api/search?q={enc}&kind={kind}");
                match crate::api::get_json::<Vec<FileNode>>(&url).await {
                    Ok(list) => {
                        crumbs.set(vec![Breadcrumb { id: None, name: "Search results".into() }]);
                        items.set(list);
                    }
                    Err(e) => toast.set(Some(e)),
                }
                return;
            }
            let mut url = format!("/api/nodes?view={view}&kind={kind}&sort={sort}&dir={}", if desc { "desc" } else { "asc" });
            if let Some(p) = pid { url.push_str(&format!("&parent_id={p}")); }
            if let Some(d) = did { url.push_str(&format!("&drive_id={d}")); }
            match crate::api::get_json::<ListResp>(&url).await {
                Ok(resp) => {
                    crumbs.set(resp.breadcrumbs);
                    items.set(resp.items);
                    quota.set(resp.quota);
                }
                Err(e) => toast.set(Some(e)),
            }
        });
    }
}

async fn gloo_sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}
