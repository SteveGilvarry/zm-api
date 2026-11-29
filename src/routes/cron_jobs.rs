use crate::handlers::cron_jobs;
use crate::server::state::AppState;
use crate::util::middleware::auth_middleware;
use axum::{
    middleware,
    routing::{get, post},
    Router,
};

pub fn add_cron_job_routes(router: Router<AppState>) -> Router<AppState> {
    let api_prefix = "/api/v3";
    let protected = Router::new()
        .route(
            &format!("{api_prefix}/cron-jobs"),
            get(cron_jobs::list_cron_jobs).post(cron_jobs::create_cron_job),
        )
        .route(
            &format!("{api_prefix}/cron-jobs/crontab"),
            post(cron_jobs::rebuild_crontab),
        )
        .route(
            &format!("{api_prefix}/cron-jobs/{{id}}"),
            get(cron_jobs::get_cron_job)
                .patch(cron_jobs::update_cron_job)
                .delete(cron_jobs::delete_cron_job),
        )
        .layer(middleware::from_fn(auth_middleware));
    router.merge(protected)
}
