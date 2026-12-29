use jiff::Timestamp;
use serde::Serialize;
use utoipa::ToSchema;

use crate::identity::application::AuthSession;
use crate::identity::domain::{Grants, RegisteredPermission, Role, RoleName, User};

#[derive(Debug, Serialize, ToSchema)]
pub struct UserResponse {
    pub id: String,
    pub keycloak_id: String,
    pub email: String,
    pub first_name: String,
    pub last_name: String,
    #[schema(value_type = Vec<String>)]
    pub roles: Vec<RoleName>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl From<User> for UserResponse {
    fn from(user: User) -> Self {
        Self {
            id: user.id.to_string(),
            keycloak_id: user.keycloak_id.to_string(),
            email: user.email.to_string(),
            first_name: user.first_name,
            last_name: user.last_name,
            roles: user.roles,
            created_at: user.created_at,
            updated_at: user.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionResponse {
    pub user: SessionUser,
    #[schema(value_type = Vec<String>)]
    pub roles: Vec<RoleName>,
}

/// The signed-in person, known by the identifier Keycloak gave them.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionUser {
    pub id: String,
    pub email: String,
}

impl From<&AuthSession> for SessionResponse {
    fn from(session: &AuthSession) -> Self {
        Self {
            user: SessionUser {
                id: session.identity.keycloak_id.to_string(),
                email: session.identity.email.to_string(),
            },
            roles: session.identity.roles.clone(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleResponse {
    #[schema(value_type = String)]
    pub name: RoleName,
    pub description: String,
    pub unrestricted: bool,
    pub permissions: Vec<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl From<Role> for RoleResponse {
    fn from(role: Role) -> Self {
        Self {
            name: role.name,
            description: role.description,
            unrestricted: role.unrestricted,
            permissions: role.permissions.into_iter().collect(),
            created_at: role.created_at,
            updated_at: role.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModuleResponse {
    pub module: String,
    pub permissions: Vec<PermissionResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PermissionResponse {
    pub name: String,
    pub description: String,
}

impl ModuleResponse {
    /// The permissions grouped by the module that declares them; `permissions`
    /// comes sorted by module, then name.
    #[must_use]
    pub fn grouped(permissions: Vec<RegisteredPermission>) -> Vec<Self> {
        let mut modules: Vec<Self> = Vec::new();
        for permission in permissions {
            let entry = PermissionResponse {
                name: permission.name,
                description: permission.description,
            };
            match modules.last_mut() {
                Some(module) if module.module == permission.module => module.permissions.push(entry),
                _ => modules.push(Self {
                    module: permission.module,
                    permissions: vec![entry],
                }),
            }
        }
        modules
    }
}

/// What the caller's roles grant: every permission when `unrestricted`.
#[derive(Debug, Serialize, ToSchema)]
pub struct GrantsResponse {
    pub unrestricted: bool,
    pub permissions: Vec<String>,
}

impl From<&Grants> for GrantsResponse {
    fn from(grants: &Grants) -> Self {
        Self {
            unrestricted: grants.is_unrestricted(),
            permissions: grants.permissions().iter().cloned().collect(),
        }
    }
}
