use crate::state::{new_id, now_ts};
use geode_shared::{Breadcrumb, QuotaInfo, Role};
use rusqlite::{params, Connection};

pub fn resolve_role(conn: &Connection, user_id: &str, node_id: &str) -> Option<Role> {
    let mut cur = Some(node_id.to_string());
    let mut best: Option<Role> = None;
    let mut depth = 0;
    while let Some(id) = cur {
        depth += 1;
        if depth > 64 {
            break;
        }
        let Ok((owner_id, drive_id, parent_id)) = conn.query_row(
            "SELECT owner_id, drive_id, parent_id FROM nodes WHERE id = ?1",
            [&id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)),
        ) else {
            break;
        };
        if owner_id == user_id && drive_id.is_none() {
            return Some(Role::Owner);
        }
        if let Some(did) = drive_id.as_deref()
            && let Ok(r_str) = conn.query_row(
                "SELECT role FROM shared_drive_members WHERE drive_id = ?1 AND user_id = ?2",
                params![did, user_id],
                |r| r.get::<_, String>(0),
            ) {
                let role = Role::parse(&r_str);
                best = max_role(best, role);
            }
        if let Ok(r_str) = conn.query_row(
            "SELECT role FROM shares WHERE node_id = ?1 AND target_user_id = ?2",
            params![id, user_id],
            |r| r.get::<_, String>(0),
        ) {
            let role = Role::parse(&r_str);
            best = max_role(best, role);
        }
        cur = parent_id;
    }
    best
}

pub fn drive_role(conn: &Connection, user_id: &str, drive_id: &str) -> Option<Role> {
    conn.query_row(
        "SELECT role FROM shared_drive_members WHERE drive_id = ?1 AND user_id = ?2",
        params![drive_id, user_id],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .map(|s| Role::parse(&s))
}

fn max_role(a: Option<Role>, b: Role) -> Option<Role> {
    match a {
        Some(prev) if prev.rank() >= b.rank() => Some(prev),
        _ => Some(b),
    }
}

pub fn user_storage_used(conn: &Connection, user_id: &str) -> u64 {
    conn.query_row(
        "SELECT COALESCE(SUM(size), 0) FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND is_folder = 0",
        [user_id],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
    .max(0) as u64
}

pub fn quota_info(conn: &Connection, user_id: &str, quota_bytes: u64) -> QuotaInfo {
    let used_bytes = user_storage_used(conn, user_id);
    let files_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND is_folder = 0 AND trashed_at IS NULL",
            [user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let folders_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND is_folder = 1 AND trashed_at IS NULL",
            [user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let trashed_bytes: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(size), 0) FROM nodes WHERE owner_id = ?1 AND drive_id IS NULL AND is_folder = 0 AND trashed_at IS NOT NULL",
            [user_id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    QuotaInfo {
        used_bytes,
        quota_bytes,
        files_count: files_count.max(0) as u64,
        folders_count: folders_count.max(0) as u64,
        trashed_bytes: trashed_bytes.max(0) as u64,
    }
}

pub fn build_breadcrumbs(conn: &Connection, user_id: &str, parent_id: Option<&str>, drive_id: Option<&str>) -> Vec<Breadcrumb> {
    let mut chain = Vec::new();
    let mut cur = parent_id.map(str::to_string);
    let mut depth = 0;
    while let Some(id) = cur {
        depth += 1;
        if depth > 32 || resolve_role(conn, user_id, &id).is_none() {
            break;
        }
        let Ok((name, p)) = conn.query_row(
            "SELECT name, parent_id FROM nodes WHERE id = ?1",
            [&id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        ) else {
            break;
        };
        chain.push(Breadcrumb { id: Some(id), name });
        cur = p;
    }
    chain.reverse();
    let root_name = if let Some(did) = drive_id {
        conn.query_row("SELECT name FROM shared_drives WHERE id = ?1", [did], |r| r.get(0))
            .unwrap_or_else(|_| "Shared Drive".into())
    } else {
        "My Drive".into()
    };
    let mut out = vec![Breadcrumb { id: None, name: root_name }];
    out.extend(chain);
    out
}

pub fn log_activity(conn: &Connection, node_id: Option<&str>, node_name: &str, actor_id: &str, action: &str, detail: &str) {
    let _ = conn.execute(
        "INSERT INTO activities(id, node_id, node_name, actor_id, action, detail, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![new_id(), node_id, node_name, actor_id, action, detail, now_ts()],
    );
}
