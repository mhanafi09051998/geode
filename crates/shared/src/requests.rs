use crate::models::{
    Breadcrumb, FileNode, PublicLink, QuotaInfo, Role, ShareGrant,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtpRequestReq {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtpRequestResp {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dev_code: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtpVerifyReq {
    pub email: String,
    pub code: String,
    pub name: Option<String>,
    #[serde(default = "default_true")]
    pub remember: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebdavPasswordResp {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicConfigResp {
    pub app_name: String,
    pub public_url: String,
    pub smtp_enabled: bool,
    pub wopi_enabled: bool,
    pub dev_otp_mode: bool,
    #[serde(default)]
    pub craft_apps: crate::models::CraftAppsInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResp {
    pub token: String,
    pub user: crate::models::UserInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListResp {
    pub view: String,
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
    pub breadcrumbs: Vec<Breadcrumb>,
    pub items: Vec<FileNode>,
    pub quota: QuotaInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeDetailResp {
    pub node: FileNode,
    pub breadcrumbs: Vec<Breadcrumb>,
    pub shares: Vec<ShareGrant>,
    pub links: Vec<PublicLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateFolderReq {
    pub name: String,
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameReq {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoveReq {
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyReq {
    pub name: Option<String>,
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StarReq {
    pub starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorReq {
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShareUserReq {
    pub email: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateLinkReq {
    pub role: Role,
    pub password: Option<String>,
    pub allow_download: bool,
    pub expires_hours: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkAccessReq {
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicLinkInfoResp {
    pub token: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub is_folder: bool,
    pub kind: crate::models::NodeKind,
    pub role: Role,
    pub allow_download: bool,
    pub needs_password: bool,
    pub expired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSharedDriveReq {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddDriveMemberReq {
    pub email: String,
    pub role: Role,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommentReq {
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateOfficeReq {
    pub name: String,
    pub kind: String,
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveOfficeReq {
    pub content_json: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeDocResp {
    pub node: FileNode,
    pub content_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadInitReq {
    pub filename: String,
    pub mime: Option<String>,
    pub total_size: u64,
    pub parent_id: Option<String>,
    pub drive_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateQuotaReq {
    pub quota_bytes: u64,
    pub is_admin: Option<bool>,
}
