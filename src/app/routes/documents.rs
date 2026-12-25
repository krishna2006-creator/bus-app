use super::super::*;

fn document_json(row: &sqlx::postgres::PgRow) -> Value {
    let path: String = row.try_get("file_path").unwrap_or_default();
    let file_type = match FsPath::new(&path)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "pdf" => "pdf",
        "jpg" | "jpeg" | "png" => "image",
        _ => "file",
    };
    json!({
        "id":row.try_get::<i64,_>("id").unwrap_or_default(),
        "name":row.try_get::<String,_>("name").unwrap_or_default(),
        "url":format!("/uploads/{path}"),
        "file_type":file_type,
        "uploaded_at":row.try_get::<Option<String>,_>("created_at").unwrap_or(None).unwrap_or_default(),
        "description":row.try_get::<Option<String>,_>("description").unwrap_or(None),
        "category":row.try_get::<Option<String>,_>("category").unwrap_or(None).unwrap_or_else(||"general".into())
    })
}

pub(super) async fn documents(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    let rows = sqlx::query("SELECT d.id,d.name,d.file_path,d.description,d.category,CAST(d.created_at AS TEXT) AS created_at FROM documents d WHERE NOT EXISTS (SELECT 1 FROM user_dismissed_items x WHERE x.user_id=$1 AND x.item_type='document' AND x.item_id=d.id) ORDER BY d.created_at DESC")
        .bind(user["id"].as_str().unwrap_or_default())
        .fetch_all(&state.db).await.map_err(db_error)?;
    Ok(Json(Value::Array(rows.iter().map(document_json).collect())))
}

pub(super) async fn upload_document(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let user = current_user(&headers, &state).await?;
    require_role(&user, &["admin", "staff"])?;
    let mut name = None;
    let mut description = None;
    let mut category = "general".to_owned();
    let mut saved_file: Option<(String, Vec<u8>)> = None;
    while let Some(field) = multipart.next_field().await.map_err(internal)? {
        match field.name().unwrap_or_default() {
            "name" => name = Some(field.text().await.map_err(internal)?),
            "description" => description = Some(field.text().await.map_err(internal)?),
            "category" => category = field.text().await.map_err(internal)?,
            "file" => {
                let filename = field.file_name().unwrap_or("document").to_owned();
                let bytes = field.bytes().await.map_err(internal)?;
                saved_file = Some((filename, bytes.to_vec()));
            }
            _ => {}
        }
    }
    let name = name
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| bad_request("Document name is required"))?;
    let (filename, bytes) = saved_file.ok_or_else(|| bad_request("Document file is required"))?;
    let filename = FsPath::new(&filename)
        .file_name()
        .and_then(|v| v.to_str())
        .filter(|v| !v.is_empty())
        .unwrap_or("document")
        .to_owned();
    let extension = FsPath::new(&filename)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("");
    let stored_name = format!(
        "{}_{}.{}",
        Utc::now().timestamp_millis(),
        uuid::Uuid::new_v4(),
        extension
    );
    let destination = state.uploads.join(&stored_name);
    fs::write(&destination, &bytes).await.map_err(internal)?;
    let file_type = match extension.to_ascii_lowercase().as_str() {
        "pdf" => "pdf",
        "jpg" | "jpeg" | "png" => "image",
        _ => "file",
    };
    let inserted = sqlx::query("INSERT INTO documents(name,description,file_path,file_size,file_type,category,uploaded_by_id) VALUES($1,$2,$3,$4,$5,$6,$7) RETURNING id")
        .bind(&name).bind(description).bind(&stored_name).bind(bytes.len() as i64)
        .bind(file_type).bind(category).bind(user["id"].as_str().unwrap_or_default())
        .fetch_one(&state.db).await.map_err(|error| {
            let _ = std::fs::remove_file(&destination);
            db_error(error)
        })?;
    let id: i64 = inserted.try_get("id").map_err(internal)?;
    let url = format!("/uploads/{stored_name}");
    let uploader_id = user["id"].as_str().unwrap_or_default().to_owned();
    let notification_state = state.clone();
    let notification_data = json!({
        "file_name": name,
        "url": url,
        "document_id": id,
        "notificationType": "document",
        "targetScreen": "/student/documents",
        "entityId": id.to_string()
    });
    tokio::spawn(async move {
        super::notifications::notify_role(
            &notification_state,
            "all",
            Some(&uploader_id),
            "New Document Available",
            &format!("A new document '{name}' has been uploaded."),
            "DOCUMENT_SHARED",
            notification_data,
        )
        .await;
    });
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "info":format!("file '{stored_name}' saved and notification sent"),
            "document_id":id,
            "url":url
        })),
    ))
}

pub(super) async fn get_document(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let _ = current_user(&headers, &state).await?;
    let row = sqlx::query("SELECT id,name,file_path,description,category,CAST(created_at AS TEXT) AS created_at FROM documents WHERE id=$1")
        .bind(id).fetch_optional(&state.db).await.map_err(db_error)?
        .ok_or_else(|| not_found("Document not found"))?;
    Ok(Json(document_json(&row)))
}

pub(super) async fn download_document(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let _ = current_user(&headers, &state).await?;
    let row = sqlx::query("SELECT name,file_path FROM documents WHERE id=$1")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Document metadata not found"))?;
    let filename: String = row.try_get("file_path").map_err(internal)?;
    let name: String = row.try_get("name").map_err(internal)?;
    let safe_path = FsPath::new(&filename)
        .file_name()
        .ok_or_else(|| not_found("Document file not found"))?;
    let bytes = fs::read(state.uploads.join(safe_path))
        .await
        .map_err(|_| not_found("Document file not found on server"))?;
    let encoded_name: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .collect();
    Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{encoded_name}\""),
        )
        .body(Body::from(bytes))
        .map_err(internal)
}

pub(super) async fn delete_document(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    require_role(&current_user(&headers, &state).await?, &["admin", "staff"])?;
    let row = sqlx::query("DELETE FROM documents WHERE id=$1 RETURNING file_path")
        .bind(id)
        .fetch_optional(&state.db)
        .await
        .map_err(db_error)?
        .ok_or_else(|| not_found("Document not found"))?;
    if let Ok(filename) = row.try_get::<String, _>("file_path") {
        if let Some(name) = FsPath::new(&filename).file_name() {
            let path = state.uploads.join(name);
            if let Err(error) = fs::remove_file(path).await {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(internal(error));
                }
            }
        }
    }
    Ok(Json(
        json!({"status":"success","message":"Document deleted successfully"}),
    ))
}

pub(super) async fn dismiss_document(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let user = current_user(&headers, &state).await?;
    sqlx::query("INSERT INTO user_dismissed_items(user_id,item_type,item_id) VALUES($1,'document',$2) ON CONFLICT DO NOTHING")
        .bind(user["id"].as_str().unwrap_or_default()).bind(id)
        .execute(&state.db).await.map_err(db_error)?;
    Ok(Json(
        json!({"status":"dismissed","message":"Document dismissed from your view"}),
    ))
}
