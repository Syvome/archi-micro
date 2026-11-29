use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqlitePoolOptions;
use sqlx::{FromRow, SqlitePool};
use utoipa::{IntoParams, OpenApi, ToSchema};
use utoipa_swagger_ui::SwaggerUi;

#[derive(Deserialize, ToSchema)]
struct TaskCreate {
    title: String,
    #[serde(default)]
    done: bool,
}

#[derive(Serialize, Clone, ToSchema, FromRow)]
struct Task {
    id: i64,
    title: String,
    done: bool,
}

#[derive(Deserialize, IntoParams)]
struct DoneQuery {
    done: bool,
}

#[derive(Clone)]
struct AppState {
    db: SqlitePool,
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Task Service API",
        version = "0.2.0",
        description = "API de gestion de tâches en Rust avec Axum, SQLite et Swagger UI"
    ),
    paths(
        root,
        list_tasks,
        create_task,
        toggle_task,
        delete_task
    ),
    components(schemas(TaskCreate, Task))
)]
struct ApiDoc;

#[tokio::main]
async fn main() {
    // Crée le fichier tasks.db s'il n'existe pas et ouvre un pool de connexions
    let db = SqlitePoolOptions::new()
        .max_connections(5)
        .connect("sqlite://tasks.db?mode=rwc")
        .await
        .expect("Impossible de se connecter à SQLite");

    // Crée la table tasks au démarrage si besoin
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS tasks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            done BOOLEAN NOT NULL DEFAULT 0
        )",
    )
    .execute(&db)
    .await
    .expect("Impossible de créer la table tasks");

    let state = AppState { db };

    let swagger: Router<()> = SwaggerUi::new("/swagger-ui")
        .url("/api-docs/openapi.json", ApiDoc::openapi())
        .into();

    let task_routes = Router::new()
        .route("/", get(root))
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/:id", patch(toggle_task).delete(delete_task))
        .with_state(state);

    let app = Router::new().merge(swagger).merge(task_routes);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:8000")
        .await
        .unwrap();

    println!("Serveur lancé sur http://127.0.0.1:8000");
    println!("Swagger UI disponible sur http://127.0.0.1:8000/swagger-ui");
    axum::serve(listener, app).await.unwrap();
}

#[utoipa::path(
    get,
    path = "/",
    responses((status = 200, description = "État du service", body = String))
)]
async fn root() -> &'static str {
    "Task API (Rust + SQLite) is running"
}

#[utoipa::path(
    get,
    path = "/tasks",
    responses((status = 200, description = "Liste des tâches", body = [Task]))
)]
async fn list_tasks(State(state): State<AppState>) -> Result<Json<Vec<Task>>, StatusCode> {
    let tasks = sqlx::query_as::<_, Task>("SELECT id, title, done FROM tasks ORDER BY id")
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(tasks))
}

#[utoipa::path(
    post,
    path = "/tasks",
    request_body = TaskCreate,
    responses((status = 201, description = "Tâche créée", body = Task))
)]
async fn create_task(
    State(state): State<AppState>,
    Json(payload): Json<TaskCreate>,
) -> Result<(StatusCode, Json<Task>), StatusCode> {
    let task = sqlx::query_as::<_, Task>(
        "INSERT INTO tasks (title, done) VALUES (?1, ?2) RETURNING id, title, done",
    )
    .bind(payload.title)
    .bind(payload.done)
    .fetch_one(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok((StatusCode::CREATED, Json(task)))
}

#[utoipa::path(
    patch,
    path = "/tasks/{id}",
    params(
        ("id" = i64, Path, description = "Identifiant de la tâche"),
        DoneQuery
    ),
    responses(
        (status = 200, description = "Tâche mise à jour", body = Task),
        (status = 404, description = "Tâche introuvable")
    )
)]
async fn toggle_task(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<DoneQuery>,
) -> Result<Json<Task>, StatusCode> {
    let task = sqlx::query_as::<_, Task>(
        "UPDATE tasks SET done = ?1 WHERE id = ?2 RETURNING id, title, done",
    )
    .bind(query.done)
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    match task {
        Some(t) => Ok(Json(t)),
        None => Err(StatusCode::NOT_FOUND),
    }
}

#[utoipa::path(
    delete,
    path = "/tasks/{id}",
    params(("id" = i64, Path, description = "Identifiant de la tâche")),
    responses(
        (status = 204, description = "Tâche supprimée"),
        (status = 404, description = "Tâche introuvable")
    )
)]
async fn delete_task(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    let result = sqlx::query("DELETE FROM tasks WHERE id = ?1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    if result.rows_affected() > 0 {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}