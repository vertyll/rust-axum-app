use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use validator::Validate;

use super::Files;
use crate::files::application::permissions::{FilesManage, FilesView};
use crate::files::application::ports::FileStorage;
use crate::files::application::service::FilesService;
use crate::files::domain::{FileId, FileRepository};
use crate::files::infrastructure::http::error::ApiError;
use crate::files::infrastructure::http::requests::{UpdateFileRequest, UploadTicketRequest};
use crate::files::infrastructure::http::responses::{FileResponse, LinkResponse, UploadTicketResponse};
use crate::identity::guards::Permitted;
use crate::shared_http::pagination::{PageQuery, PageResponse, PagedList};
use crate::shared_http::problem::{JsonBody, PathParam};

pub fn files_router<R, S>(files: Arc<FilesService<R, S>>) -> OpenApiRouter
where
    R: FileRepository,
    S: FileStorage,
{
    OpenApiRouter::new()
        .routes(routes!(list_files))
        .routes(routes!(upload_ticket))
        .routes(routes!(get_file, update_file, delete_file))
        .routes(routes!(confirm_upload))
        .routes(routes!(download_link))
        .routes(routes!(soft_delete_file))
        .with_state(files)
}

#[utoipa::path(
    get,
    path = "/",
    tag = "Files",
    summary = "Get the files by pages",
    params(
        PageQuery,
        ("Prefer" = Option<String>, Header, description = "With return=total-count the page says how many entries the list has."),
    ),
    security(("bearerAuth" = ["FILES_VIEW"])),
    responses((status = 200, description = "A page of the files.", body = PageResponse<FileResponse>)),
)]
async fn list_files<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesView>,
    list: PagedList<i64>,
) -> Result<PageResponse<FileResponse>, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    Ok(list.answer(files.list(list.page()).await?))
}

#[utoipa::path(
    get,
    path = "/{id}",
    tag = "Files",
    summary = "Get a file",
    params(("id" = i64, Path)),
    security(("bearerAuth" = ["FILES_VIEW"])),
    responses((status = 200, description = "The file.", body = FileResponse)),
)]
async fn get_file<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesView>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<FileResponse>, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    Ok(Json(files.get(FileId(id)).await?.into()))
}

#[utoipa::path(
    post,
    path = "/upload-tickets",
    tag = "Files",
    summary = "Ask to upload a file",
    request_body = UploadTicketRequest,
    security(("bearerAuth" = ["FILES_MANAGE"])),
    responses((status = 200, description = "The file awaiting its bytes, and where to send them.", body = UploadTicketResponse)),
)]
async fn upload_ticket<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesManage>,
    JsonBody(request): JsonBody<UploadTicketRequest>,
) -> Result<Json<UploadTicketResponse>, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    request.validate()?;
    Ok(Json(files.request_upload(request.into()).await?.into()))
}

#[utoipa::path(
    put,
    path = "/{id}/confirmation",
    tag = "Files",
    summary = "Confirm that a file was uploaded",
    params(("id" = i64, Path)),
    security(("bearerAuth" = ["FILES_MANAGE"])),
    responses((status = 200, description = "The file.", body = FileResponse)),
)]
async fn confirm_upload<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesManage>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<FileResponse>, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    Ok(Json(files.confirm_upload(FileId(id)).await?.into()))
}

#[utoipa::path(
    get,
    path = "/{id}/download-link",
    tag = "Files",
    summary = "Get a link to download a file",
    params(("id" = i64, Path)),
    security(("bearerAuth" = ["FILES_VIEW"])),
    responses((status = 200, description = "The link.", body = LinkResponse)),
)]
async fn download_link<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesView>,
    PathParam(id): PathParam<i64>,
) -> Result<Json<LinkResponse>, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    Ok(Json(files.download_link(FileId(id)).await?.into()))
}

#[utoipa::path(
    patch,
    path = "/{id}",
    tag = "Files",
    summary = "Change what is known of a file",
    params(("id" = i64, Path)),
    request_body = UpdateFileRequest,
    security(("bearerAuth" = ["FILES_MANAGE"])),
    responses((status = 200, description = "The file.", body = FileResponse)),
)]
async fn update_file<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesManage>,
    PathParam(id): PathParam<i64>,
    JsonBody(request): JsonBody<UpdateFileRequest>,
) -> Result<Json<FileResponse>, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    request.validate()?;
    Ok(Json(files.update(FileId(id), request.into()).await?.into()))
}

#[utoipa::path(
    delete,
    path = "/{id}",
    tag = "Files",
    summary = "Delete a file for good",
    params(("id" = i64, Path)),
    security(("bearerAuth" = ["FILES_MANAGE"])),
    responses((status = 204, description = "The file is gone.")),
)]
async fn delete_file<R, S>(
    State(files): Files<R, S>,
    Permitted(_caller, _): Permitted<FilesManage>,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    files.delete(FileId(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/{id}/soft-deletion",
    tag = "Files",
    summary = "Move a file to the deleted ones",
    params(("id" = i64, Path)),
    security(("bearerAuth" = ["FILES_MANAGE"])),
    responses((status = 204, description = "The file is marked as deleted.")),
)]
async fn soft_delete_file<R, S>(
    State(files): Files<R, S>,
    Permitted(caller, _): Permitted<FilesManage>,
    PathParam(id): PathParam<i64>,
) -> Result<StatusCode, ApiError>
where
    R: FileRepository,
    S: FileStorage,
{
    files.soft_delete(FileId(id), caller.user_id.0).await?;
    Ok(StatusCode::NO_CONTENT)
}
