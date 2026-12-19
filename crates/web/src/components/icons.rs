use geode_shared::NodeKind;
use leptos::prelude::*;

#[component]
pub fn GeodeLogo(#[prop(default = 28)] size: u32) -> impl IntoView {
    view! {
        <svg width=size height=size viewBox="0 0 32 32" aria-hidden="true">
            <polygon points="16,2 28,9 28,23 16,30 4,23 4,9" fill="#0B57D0"/>
            <polygon points="16,7 23,11 23,21 16,25 9,21 9,11" fill="#C2E7FF"/>
            <polygon points="16,7 23,11 16,16 9,11" fill="#FFFFFF"/>
        </svg>
    }
}

#[component]
pub fn KindIcon(kind: NodeKind, #[prop(default = "#5f6368")] color: &'static str) -> impl IntoView {
    let (fill, path) = match kind {
        NodeKind::Folder => (color, "M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z"),
        NodeKind::Doc => ("#1a73e8", "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6zm2 14H8v-2h8v2zm0-4H8v-2h8v2zm-3-5V3.5L18.5 9H13z"),
        NodeKind::Sheet => ("#188038", "M19 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V5a2 2 0 0 0-2-2zm0 8h-6V5h6v6zm-8-6v6H5V5h6zm-6 8h6v6H5v-6zm8 6v-6h6v6h-6z"),
        NodeKind::Slides => ("#f9ab00", "M19 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V5a2 2 0 0 0-2-2zm0 16H5V7h14v12z"),
        NodeKind::Pdf => ("#dc2626", "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6zm-1 9H9v4h2v-1h2a1.5 1.5 0 0 0 0-3z"),
        NodeKind::Image => ("#0f9d58", "M21 19V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2zM8.5 13.5l2.5 3 3.5-4.5 4.5 6H5l3.5-4.5z"),
        NodeKind::Video => ("#d93025", "M17 10.5V7a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-3.5l4 4v-11l-4 4z"),
        NodeKind::Audio => ("#9334e6", "M12 3v10.55A4 4 0 1 0 14 17V7h4V3h-6z"),
        NodeKind::Code => ("#1967d2", "M9.4 16.6L4.8 12l4.6-4.6L8 6l-6 6 6 6 1.4-1.4zm5.2 0l4.6-4.6-4.6-4.6L16 6l6 6-6 6-1.4-1.4z"),
        NodeKind::Archive => ("#e37400", "M20 6h-8l-2-2H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2zm-2 6h-2v2h-2v-2h-2v-2h2V8h2v2h2v2z"),
        NodeKind::Other => ("#5f6368", "M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6zm-1 7V3.5L18.5 9H13z"),
    };
    view! {
        <svg width="20" height="20" viewBox="0 0 24 24" fill=fill aria-hidden="true">
            <path d=path/>
        </svg>
    }
}

#[component]
pub fn SvgIcon(path: &'static str, #[prop(default = 20)] size: u32) -> impl IntoView {
    view! {
        <svg width=size height=size viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
            <path d=path/>
        </svg>
    }
}
