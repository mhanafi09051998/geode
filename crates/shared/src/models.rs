use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Editor,
    Commenter,
    Viewer,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Editor => "editor",
            Self::Commenter => "commenter",
            Self::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "owner" => Self::Owner,
            "editor" => Self::Editor,
            "commenter" => Self::Commenter,
            _ => Self::Viewer,
        }
    }

    pub fn can_edit(self) -> bool {
        matches!(self, Self::Owner | Self::Editor)
    }

    pub fn can_comment(self) -> bool {
        matches!(self, Self::Owner | Self::Editor | Self::Commenter)
    }

    pub fn is_owner(self) -> bool {
        matches!(self, Self::Owner)
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Owner => 4,
            Self::Editor => 3,
            Self::Commenter => 2,
            Self::Viewer => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Folder,
    Doc,
    Sheet,
    Slides,
    Pdf,
    Image,
    Video,
    Audio,
    Code,
    Archive,
    Other,
}

impl NodeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "Folder",
            Self::Doc => "Document",
            Self::Sheet => "Spreadsheet",
            Self::Slides => "Presentation",
            Self::Pdf => "PDF",
            Self::Image => "Image",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Code => "Text / Code",
            Self::Archive => "Archive",
            Self::Other => "File",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: String,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    pub quota_bytes: u64,
    pub used_bytes: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileNode {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub drive_id: Option<String>,
    pub parent_id: Option<String>,
    pub name: String,
    pub is_folder: bool,
    pub kind: NodeKind,
    pub mime: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub color: String,
    pub starred: bool,
    pub trashed_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Breadcrumb {
    pub id: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedDrive {
    pub id: String,
    pub name: String,
    pub color: String,
    pub created_by: String,
    pub created_at: i64,
    pub my_role: Role,
    pub members: Vec<SharedDriveMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SharedDriveMember {
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareGrant {
    pub id: String,
    pub node_id: String,
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub role: Role,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicLink {
    pub token: String,
    pub node_id: String,
    pub role: Role,
    pub has_password: bool,
    pub allow_download: bool,
    pub expires_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileVersion {
    pub id: String,
    pub node_id: String,
    pub version_num: u32,
    pub sha256: String,
    pub size: u64,
    pub author_name: String,
    pub created_at: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommentItem {
    pub id: String,
    pub node_id: String,
    pub author_id: String,
    pub author_name: String,
    pub body: String,
    pub resolved: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityItem {
    pub id: String,
    pub node_id: Option<String>,
    pub node_name: String,
    pub actor_name: String,
    pub action: String,
    pub detail: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaInfo {
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub files_count: u64,
    pub folders_count: u64,
    pub trashed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadInitResp {
    pub upload_id: String,
    pub chunk_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocPayload {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SheetPayload {
    pub title: String,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlidePage {
    pub heading: String,
    pub body: String,
    pub bg: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlidesPayload {
    pub title: String,
    pub slides: Vec<SlidePage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsEvent {
    pub kind: String,
    pub node_id: Option<String>,
    pub parent_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftAppsInfo {
    pub wordcraft: bool,
    pub gridcraft: bool,
    pub deckcraft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollabPeer {
    pub user_id: String,
    pub name: String,
    pub email: String,
    pub color: String,
    pub role: Role,
    pub editing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CollabMsg {
    Presence {
        peers: Vec<CollabPeer>,
    },
    DocUpdated {
        node_id: String,
        version_num: u32,
        author_id: String,
        author_name: String,
        size: u64,
        updated_at: i64,
    },
    CommentAdded {
        comment: CommentItem,
    },
    Editing {
        active: bool,
    },
}
