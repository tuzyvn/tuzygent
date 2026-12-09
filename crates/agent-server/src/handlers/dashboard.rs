use axum::response::Html;

/// Trả về giao diện HTML Web Dashboard (engine và task)
pub async fn dashboard_handler() -> Html<&'static str> {
    Html(crate::dashboard_html::DASHBOARD_HTML)
}
