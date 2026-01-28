use actix_cors::Cors;

use actix_web::{
    App, HttpServer,
    middleware::Logger,
    web::{self},
};
use video_analysis_system::shared::json_config::json_config;
use video_analysis_system::{Config, VideoAnalysisService, VideoS3Config, create_pool, handler};

/// A helper function to create all required services
async fn create_services() -> (Config, VideoS3Config, VideoAnalysisService) {
    dotenvy::dotenv().ok();
    env_logger::init();

    // Load configuration
    let config = Config::from_env();

    // Load Video S3 configuration
    let s3_config = VideoS3Config::from_env();

    // Create database connection pool
    let db_pool = match create_pool(&config.database_url).await {
        Ok(pool) => pool,
        Err(e) => {
            eprintln!("Failed to create database pool: {e}");
            eprintln!(
                "Tip: if your Postgres requires TLS, set `DATABASE_URL` with `?sslmode=require`."
            );
            eprintln!(
                "Tip: if you're using RDS, ensure the DB security group allows your current public IP."
            );
            std::process::exit(1);
        }
    };

    // Create video analysis service (direct-to-S3 presigned upload flow)
    let video_analysis_service =
        match VideoAnalysisService::new(db_pool.clone(), s3_config.clone()).await {
            Ok(svc) => svc,
            Err(e) => {
                eprintln!("Failed to create video analysis service: {e}");
                std::process::exit(1);
            }
        };

    log::info!("✅ Video analysis service initialized");

    (config, s3_config, video_analysis_service)
}

/// Original main function - starts the server
#[actix_web::main]
async fn main() -> std::io::Result<()> {
    let (config, s3_config, video_analysis_service) = create_services().await;

    let bind_address = format!("{}:{}", config.server_host, config.server_port);
    let full_url = format!("http://{}", bind_address);

    log::info!("🚀 Server is running");
    log::info!("📍 Full URL: {}", full_url);
    log::info!("🔗 Health Check: {}/health", full_url);
    log::info!("🪣 S3 Bucket: {}", s3_config.bucket_name);
    log::info!("🌍 S3 Region: {}", s3_config.region);

    let video_analysis_service = web::Data::new(video_analysis_service);

    // Start HTTP server
    HttpServer::new(move || {
        let cors = Cors::default()
            .allowed_origin_fn(|origin, _req_head| {
                origin.as_bytes().starts_with(b"http://localhost")
                    || origin.as_bytes().starts_with(b"https://localhost")
                    || origin.as_bytes().starts_with(b"http://127.0.0.1")
                    || origin.as_bytes().starts_with(b"https://127.0.0.1")
            })
            .allowed_methods(vec!["GET", "POST", "PUT", "DELETE"])
            .allow_any_header()
            .max_age(3600);

        App::new()
            .app_data(video_analysis_service.clone())
            .app_data(json_config())
            .wrap(cors)
            .wrap(Logger::default())
            .route("/health", web::get().to(|| async { "OK" }))
            .service(
                web::scope("/api").service(
                    web::scope("/video_analysis")
                        .route(
                            "/videos",
                            web::post().to(handler::video_analysis::init_video_uploads),
                        )
                        .route(
                            "/videos",
                            web::get().to(handler::video_analysis::get_all_videos),
                        )
                        .route(
                            "/videos/{video_id}",
                            web::delete().to(handler::video_analysis::delete_video_by_id),
                        ),
                ),
            )
    })
    .bind(&bind_address)?
    .run()
    .await
}
