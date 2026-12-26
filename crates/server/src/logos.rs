//! Organization-owned logo storage, following Accounts' bounded raster upload model.
//! Uploads are decoded, scaled and re-encoded as PNG before they become public media.
use super::*;
use axum::body::{Body, to_bytes};
use image::{ImageFormat, ImageReader, Limits};
use std::io::Cursor;

const MAX_BYTES: usize = 2 * 1024 * 1024;
const DRAFT_LIFETIME: i64 = 24 * 60 * 60;
static IMAGE_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

pub fn routes() -> Router<App> {
    Router::new()
        .route("/v1/logos", post(upload))
        .route("/v1/logos/{id}", get(show))
}
fn problem(status: u16, code: &str, message: &str) -> ApiError {
    DomainError::new(
        status,
        code,
        message,
        "Choose a PNG, JPEG or WebP image up to 2 MB and at most 4 million pixels (4096 per side).",
    )
    .into()
}
fn url_prefix(app: &App) -> String {
    format!("{}/v1/logos/", app.config.backend_url)
}
fn canonical_url(app: &App, id: &str) -> String {
    url_prefix(app) + id
}
/// Saved links to uploaded logos follow this service's address, here and in Accounts' copy. This
/// runs before any request is served: `attach` deletes an upload whose link it does not know.
pub async fn readdress(app: &App) -> ApiResult<()> {
    let moved: Vec<(String, String)> = sqlx::query_as(
        "SELECT o.org_id,l.id FROM organizations o JOIN organization_logos l ON l.org_id=o.org_id WHERE o.state->>'logo_url' LIKE '%/logos/'||l.id AND o.state->>'logo_url'<>$1||l.id",
    )
    .bind(url_prefix(app))
    .fetch_all(&app.db)
    .await?;
    for (org_id, id) in moved {
        let mut tx = app.db.begin().await?;
        let mut org = locked(&mut tx, &org_id).await?;
        let url = canonical_url(app, &id);
        // Another server may have done this one, or a member changed the logo, since the read.
        if !org
            .logo_url
            .as_deref()
            .is_some_and(|saved| saved != url && saved.ends_with(&id))
        {
            continue;
        }
        org.logo_url = Some(url);
        org.version += 1;
        save_org(&mut tx, &org).await?;
        let key = format!("projection:{}", uuid::Uuid::new_v4());
        enqueue(&mut tx, Some(&org_id), "projection", &key, json!({})).await?;
        tx.commit().await?;
    }
    Ok(())
}
fn normalize(bytes: Vec<u8>, declared: &str) -> ApiResult<(Vec<u8>, u32, u32)> {
    let format = match declared
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/webp" => ImageFormat::WebP,
        _ => {
            return Err(problem(
                415,
                "unsupported_image_type",
                "Choose a PNG, JPEG or WebP file.",
            ));
        }
    };
    if bytes.is_empty() || image::guess_format(&bytes).ok() != Some(format) {
        return Err(problem(
            422,
            "invalid_image",
            "The file contents do not match its image type.",
        ));
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(40 * 1024 * 1024);
    let mut probe = ImageReader::with_format(Cursor::new(&bytes), format);
    probe.limits(limits.clone());
    let dimensions = probe
        .into_dimensions()
        .map_err(|_| problem(422, "invalid_image", "This image header is damaged."))?;
    if dimensions.0 == 0
        || dimensions.1 == 0
        || dimensions.0 > 4096
        || dimensions.1 > 4096
        || u64::from(dimensions.0) * u64::from(dimensions.1) > 4_000_000
    {
        return Err(problem(
            422,
            "image_dimensions_too_large",
            "The logo is too large to process. Resize it to 2000 × 2000 pixels or smaller.",
        ));
    }
    let animated = match format {
        ImageFormat::Png => {
            image::codecs::png::PngDecoder::with_limits(Cursor::new(&bytes), limits.clone())
                .and_then(|decoder| decoder.is_apng())
                .unwrap_or(true)
        }
        ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(&bytes))
            .map(|decoder| decoder.has_animation())
            .unwrap_or(true),
        _ => false,
    };
    if animated {
        return Err(problem(
            422,
            "animated_image",
            "Choose a still image. Animated logos are not supported.",
        ));
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| {
        problem(
            422,
            "invalid_image",
            "This image is damaged or its dimensions are too large.",
        )
    })?;
    if image.width() == 0 || image.height() == 0 {
        return Err(problem(
            422,
            "invalid_image",
            "The image must have a visible width and height.",
        ));
    }
    let image = image.thumbnail(512, 512);
    let (width, height) = (image.width(), image.height());
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, ImageFormat::Png)
        .map_err(|_| internal("The logo could not be prepared."))?;
    Ok((output.into_inner(), width, height))
}
async fn upload(State(app): State<App>, headers: HeaderMap, body: Body) -> ApiResult<Json<Value>> {
    let a = actor(&app, &headers).await?;
    if let Some(org_id) = &a.account.org_id {
        let org = load(&app, org_id).await?;
        if !org.capabilities(&a.account.uuid).admin {
            return Err(DomainError::forbidden(
                "Only organization owners and admins can upload its logo.",
            )
            .into());
        }
    }
    let key = key(&headers)?;
    let declared = headers
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let bytes = to_bytes(body, MAX_BYTES)
        .await
        .map_err(|_| problem(413, "image_too_large", "The logo must be 2 MB or smaller."))?;
    let fingerprint =
        json!({"content_type":declared,"sha256":format!("{:x}",Sha256::digest(&bytes))});
    let op = operation(&app, &a.account.uuid, &key, "logos/upload", &fingerprint).await?;
    if let Some(result) = op.response {
        return Ok(Json(result));
    }
    let slot = IMAGE_SLOTS.try_acquire().map_err(|_| {
        DomainError::new(
            503,
            "image_processing_busy",
            "Images are being processed right now.",
            "Retry this upload in a moment.",
        )
    })?;
    let (bytes, width, height) = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        normalize(bytes.to_vec(), &declared)
    })
    .await
    .map_err(internal)??;
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(format!("logos:{}", a.account.uuid))
        .execute(&mut *tx)
        .await?;
    let saved: Option<String> =
        sqlx::query_scalar("SELECT response_cipher FROM operations WHERE operation_id=$1")
            .bind(&op.id)
            .fetch_one(&mut *tx)
            .await?;
    if let Some(saved) = saved {
        return Ok(Json(app.unseal(&saved)?));
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM organization_logo_upload_counts WHERE uploader_uuid=$1 AND created_at>$2",
    )
    .bind(&a.account.uuid)
    .bind(now() - 3600)
    .fetch_one(&mut *tx)
    .await?;
    if count >= 20 {
        return Err(DomainError::new(
            429,
            "too_many_uploads",
            "You have uploaded 20 logos in the last hour.",
            "Keep one of your existing uploads or try again later.",
        )
        .into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO organization_logos(id,uploader_uuid,content_type,image_bytes,width,height,created_at) VALUES($1,$2,'image/png',$3,$4,$5,$6)")
        .bind(&id).bind(&a.account.uuid).bind(bytes).bind(width as i32).bind(height as i32).bind(now()).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO organization_logo_upload_counts(uploader_uuid,created_at) VALUES($1,$2)",
    )
    .bind(&a.account.uuid)
    .bind(now())
    .execute(&mut *tx)
    .await?;
    let result = json!({"id":id,"logo_url":canonical_url(&app,&id),"width":width,"height":height,"expires_at":now()+DRAFT_LIFETIME});
    finish(&app, &mut tx, &op.id, &result).await?;
    tx.commit().await?;
    Ok(Json(result))
}
async fn show(State(app): State<App>, Path(id): Path<String>) -> ApiResult<Response> {
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(DomainError::missing("Logo not found.").into());
    }
    let bytes: Option<Vec<u8>> = sqlx::query_scalar("SELECT image_bytes FROM organization_logos WHERE id=$1 AND (org_id IS NOT NULL OR created_at>$2 OR EXISTS(SELECT 1 FROM organization_logo_reservations r JOIN operations o ON o.operation_id=r.operation_id WHERE r.logo_id=organization_logos.id AND o.status='pending'))")
        .bind(id).bind(now()-DRAFT_LIFETIME).fetch_optional(&app.db).await?;
    let bytes =
        bytes.ok_or_else(|| DomainError::missing("This logo was removed or its draft expired."))?;
    Ok((
        [
            ("Content-Type", "image/png"),
            ("X-Content-Type-Options", "nosniff"),
            ("Content-Security-Policy", "default-src 'none'; sandbox"),
            ("Cache-Control", "public, max-age=300"),
        ],
        bytes,
    )
        .into_response())
}
/// Resolve an explicitly supplied logo, holding its row until the org mutation commits.
pub async fn resolve(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    actor: &str,
    body: &Value,
    org_id: Option<&str>,
    current: Option<&str>,
    operation_id: &str,
) -> ApiResult<Option<Option<String>>> {
    if let Some(id) = body.get("logo_id") {
        if body.get("logo_url").is_some_and(|v| !v.is_null()) {
            return Err(
                DomainError::invalid("Choose an uploaded logo or an image URL, not both.").into(),
            );
        }
        let id = id
            .as_str()
            .ok_or_else(|| DomainError::invalid("Supply the uploaded logo ID."))?;
        let row: Option<(String, Option<String>, i64)> = sqlx::query_as(
            "SELECT uploader_uuid,org_id,created_at FROM organization_logos WHERE id=$1 FOR NO KEY UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
        let Some((uploader, attached, created)) = row else {
            return Err(DomainError::missing(
                "The uploaded logo no longer exists. Choose the image again.",
            )
            .into());
        };
        if attached
            .as_deref()
            .is_some_and(|attached| Some(attached) != org_id)
            || (uploader != actor
                && !attached
                    .as_deref()
                    .is_some_and(|attached| Some(attached) == org_id))
            || (attached.is_none() && created <= now() - DRAFT_LIFETIME && !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM organization_logo_reservations WHERE logo_id=$1 AND operation_id=$2)").bind(id).bind(operation_id).fetch_one(&mut **tx).await?)
        {
            return Err(DomainError::forbidden(
                "This logo is not available to this organization. Upload your image again.",
            )
            .into());
        }
        return Ok(Some(Some(canonical_url(app, id))));
    }
    if let Some(url) = body.get("logo_url") {
        if url.as_str() == current && current.is_some() {
            return Ok(Some(current.map(str::to_owned)));
        }
        if url
            .as_str()
            .is_some_and(|url| url.starts_with(&url_prefix(app)))
        {
            return Err(DomainError::invalid("Select the uploaded logo using its logo_id.").into());
        }
        return Ok(Some(logo_url(url.as_str())?));
    }
    Ok(None)
}
/// Pin only after local validation succeeds and the permanent org reservation is held.
pub async fn reserve(app: &App, body: &Value, operation_id: &str) -> ApiResult<()> {
    if let Some(id) = body.get("logo_id").and_then(Value::as_str) {
        // resolve holds NO KEY UPDATE, which permits this separate committed FK
        // reference while preventing deletion until the surrounding action ends.
        sqlx::query("INSERT INTO organization_logo_reservations(logo_id,operation_id) VALUES($1,$2) ON CONFLICT DO NOTHING")
            .bind(id).bind(operation_id).execute(&app.db).await?;
    }
    Ok(())
}
pub async fn attach(
    app: &App,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: &Organization,
) -> ApiResult<()> {
    let prefix = url_prefix(app);
    let id = org
        .logo_url
        .as_deref()
        .and_then(|url| url.strip_prefix(&prefix));
    if let Some(id) = id {
        sqlx::query(
            "UPDATE organization_logos SET org_id=$1 WHERE id=$2 AND (org_id IS NULL OR org_id=$1)",
        )
        .bind(&org.org_id)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    }
    sqlx::query("DELETE FROM organization_logos WHERE org_id=$1 AND id IS DISTINCT FROM $2")
        .bind(&org.org_id)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
pub async fn prune(app: &App) -> ApiResult<()> {
    sqlx::query("DELETE FROM organization_logo_upload_counts WHERE created_at<$1")
        .bind(now() - 86400)
        .execute(&app.db)
        .await?;
    sqlx::query("DELETE FROM organization_logos WHERE org_id IS NULL AND created_at<$1 AND NOT EXISTS(SELECT 1 FROM organization_logo_reservations r JOIN operations o ON o.operation_id=r.operation_id WHERE r.logo_id=organization_logos.id AND o.status='pending')")
        .bind(now() - DRAFT_LIFETIME)
        .execute(&app.db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_decoded_raster_images_are_published_and_size_is_bounded() {
        assert!(normalize(b"<svg onload='alert(1)'/>".to_vec(), "image/svg+xml").is_err());
        assert!(normalize(b"<html>not a PNG</html>".to_vec(), "image/png").is_err());
        let original = image::DynamicImage::new_rgba8(900, 600);
        let mut source = Cursor::new(Vec::new());
        original.write_to(&mut source, ImageFormat::Png).unwrap();
        let (safe, width, height) = normalize(source.into_inner(), "image/png").unwrap();
        assert_eq!((width, height), (512, 341));
        assert_eq!(image::guess_format(&safe).unwrap(), ImageFormat::Png);
        assert!(image::load_from_memory(&safe).is_ok());
    }
}
