use super::{app, config::Config};
use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
};
use christmas_greetings::postgres::{store::PgStore, PgPoolConfig};
use futures::StreamExt;
use serde_json::{json, Value};
use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tower::ServiceExt;

fn unique_suffix() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    format!("{}-{nanos}", std::process::id())
}

fn cookie_header(response: &axum::response::Response) -> String {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| {
            value
                .to_str()
                .expect("valid Set-Cookie header")
                .split(';')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("; ")
}

async fn response_json(response: axum::response::Response) -> Value {
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("response body");
    serde_json::from_slice(&bytes).expect("JSON response")
}

/// Exercises the real Axum router, authentication middleware, HTTP handlers,
/// PgStore transaction boundaries, and PostgreSQL-backed session lifecycle.
///
/// Run explicitly in the PostgreSQL CI job after migrations:
/// cargo test --bin christmas-greetings -- --ignored
#[tokio::test]
#[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
async fn participant_http_session_lifecycle_uses_postgres_atomically() {
    let pool = PgPoolConfig::from_env()
        .expect("DATABASE_URL must be configured")
        .connect_and_verify()
        .await
        .expect("PostgreSQL 18 schema must be migrated");
    let store = PgStore::new(pool.clone());
    let suffix = unique_suffix();
    let campaign_id = format!("pg4-http-{suffix}");
    let avatar_dir = std::env::temp_dir().join(format!("congratis-pg4-avatars-{suffix}"));
    let avatar_dir_string = avatar_dir.to_string_lossy().into_owned();
    let config = Config {
        host: "127.0.0.1".to_owned(),
        port: 0,
        avatar_dir: avatar_dir_string,
        cookie_secure: false,
        admin_username: "admin".to_owned(),
        admin_password_hash: "unused-test-hash".to_owned(),
        trust_proxy: false,
    };

    let token = format!("{:0<64}", hex::encode(suffix.as_bytes()));
    let token_hash = crate::shared::crypto::digest(&token);
    let token_two = format!(
        "{:0<64}",
        hex::encode(format!("{suffix}-second").as_bytes())
    );
    let token_two_hash = crate::shared::crypto::digest(&token_two);
    sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
        .bind(&campaign_id)
        .bind(format!("PG4 HTTP {suffix}"))
        .execute(&pool)
        .await
        .expect("create isolated campaign");
    let token_three = format!("{:0<64}", hex::encode(format!("{suffix}-3").as_bytes()));
    let token_three_hash = crate::shared::crypto::digest(&token_three);
    let token_four = format!("{:0<64}", hex::encode(format!("{suffix}-4").as_bytes()));
    let token_four_hash = crate::shared::crypto::digest(&token_four);
    let token_five = format!("{:0<64}", hex::encode(format!("{suffix}-5").as_bytes()));
    let token_five_hash = crate::shared::crypto::digest(&token_five);
    let other_campaign_id = format!("pg4-http-other-{suffix}");
    sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
        .bind(&other_campaign_id)
        .bind(format!("PG4 HTTP other {suffix}"))
        .execute(&pool)
        .await
        .expect("create second isolated campaign");
    sqlx::query(
        "INSERT INTO invitations (campaign_id, slot_number, token_hash) VALUES ($1, 1, $2), ($1, 2, $3), ($1, 3, $4), ($1, 4, $5)",
    )
    .bind(&campaign_id)
    .bind(&token_hash)
    .bind(&token_two_hash)
    .bind(&token_four_hash)
    .bind(&token_five_hash)
    .execute(&pool)
    .await
    .expect("create reusable participant invitations");

    let router = app::build_router(store, &config)
        .await
        .expect("build production Axum router");

    let health = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::OK);
    assert_eq!(response_json(health).await, json!({"status": "ok"}));

    let anonymous = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let exchange = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token.clone()}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exchange.status(), StatusCode::OK);
    let cookies = cookie_header(&exchange);
    let exchange_body = response_json(exchange).await;
    assert_eq!(exchange_body["subject_id"], "1");
    assert_eq!(exchange_body["role"], "participant");
    let csrf = exchange_body["csrf_token"]
        .as_str()
        .expect("CSRF token in exchange response")
        .to_owned();

    let participant_cannot_read_moderator_links = router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/admin/campaigns/{campaign_id}/links"))
                .header(header::COOKIE, &cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        participant_cannot_read_moderator_links.status(),
        StatusCode::FORBIDDEN,
        "participant sessions must never access the moderator-only links projection"
    );

    let me = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me")
                .header(header::COOKIE, &cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(me.status(), StatusCode::OK);
    let me_body = response_json(me).await;
    assert_eq!(me_body["subject_id"], "1");
    assert_eq!(me_body["role"], "participant");
    assert_eq!(me_body["csrf_token"], csrf);

    let submit_without_csrf = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "surname": "Иванов",
                        "first_name": "Иван",
                        "message": "С Новым годом!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_without_csrf.status(), StatusCode::FORBIDDEN);

    let submit = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies)
                .header("x-csrf-token", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "surname": " Иванов ",
                        "first_name": " Иван ",
                        "message": " С Новым годом! "
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit.status(), StatusCode::CREATED);
    assert_eq!(
        response_json(submit).await,
        json!({"message": "Поздравление сохранено", "ornament_number": 1})
    );

    let (event_type, event_payload): (String, Value) = sqlx::query_as(
        "SELECT event_type, payload FROM event_outbox WHERE campaign_id = $1 ORDER BY id DESC LIMIT 1",
    )
    .bind(&campaign_id)
    .fetch_one(&pool)
    .await
    .expect("read transactional greeting event");
    assert_eq!(event_type, "greeting_submitted");
    assert_eq!(
        event_payload,
        json!({"campaign_id": campaign_id, "ornament_number": 1}),
        "realtime events must not disclose greeting text or participant identity"
    );

    let duplicate_submit = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies)
                .header("x-csrf-token", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "surname": "Иванов",
                        "first_name": "Иван",
                        "message": "Вторая попытка"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(duplicate_submit.status(), StatusCode::CONFLICT);

    let greetings = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(greetings.status(), StatusCode::OK);
    let greetings_body = response_json(greetings).await;
    assert_eq!(greetings_body["phase"], "writing");
    assert_eq!(greetings_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(greetings_body["items"][0]["ornament_number"], 1);
    assert_eq!(greetings_body["items"][0]["is_mine"], true);
    assert_eq!(greetings_body["items"][0]["message"], "С Новым годом!");
    assert!(greetings_body["items"][0].get("surname").is_none());
    assert!(greetings_body["items"][0].get("avatar_url").is_none());
    let target_id = greetings_body["items"][0]["id"]
        .as_str()
        .expect("opaque public greeting ID")
        .to_owned();

    let exchange_two = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token_two}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exchange_two.status(), StatusCode::OK);
    let cookies_two = cookie_header(&exchange_two);
    let exchange_two_body = response_json(exchange_two).await;
    assert_eq!(exchange_two_body["subject_id"], "2");
    let csrf_two = exchange_two_body["csrf_token"]
        .as_str()
        .expect("second participant CSRF token")
        .to_owned();

    let submit_two = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_two)
                .header("x-csrf-token", &csrf_two)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "surname": "Петров",
                        "first_name": "Пётр",
                        "message": "Счастливого праздника!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_two.status(), StatusCode::CREATED);

    let second_writing_snapshot = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let second_writing_body = response_json(second_writing_snapshot).await;
    assert_eq!(second_writing_body["phase"], "writing");
    assert_eq!(second_writing_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        second_writing_body["items"][0]["message"],
        "Счастливого праздника!"
    );
    assert!(second_writing_body["items"][0].get("surname").is_none());
    assert_ne!(second_writing_body["items"][0]["id"], target_id);

    let like_during_writing = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/greetings/{target_id}/like"))
                .header(header::COOKIE, &cookies_two)
                .header("x-csrf-token", &csrf_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(like_during_writing.status(), StatusCode::CONFLICT);

    let exchange_four = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token_four}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exchange_four.status(), StatusCode::OK);
    let cookies_four = cookie_header(&exchange_four);
    let exchange_four_body = response_json(exchange_four).await;
    assert_eq!(exchange_four_body["subject_id"], "3");
    let csrf_four = exchange_four_body["csrf_token"]
        .as_str()
        .expect("third participant CSRF token")
        .to_owned();

    let activated_at_before_reentry: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT activated_at FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
    )
    .bind(&campaign_id)
    .fetch_one(&pool)
    .await
    .expect("read first activation timestamp");

    sqlx::query("UPDATE campaigns SET phase = 'voting' WHERE id = $1")
        .bind(&campaign_id)
        .execute(&pool)
        .await
        .expect("advance isolated campaign to voting phase");

    let reentry = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token.clone()}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reentry.status(), StatusCode::OK);
    let reentry_cookies = cookie_header(&reentry);
    let reentry_body = response_json(reentry).await;
    assert_eq!(reentry_body["subject_id"], "1");
    let reentry_csrf = reentry_body["csrf_token"]
        .as_str()
        .expect("voting re-entry CSRF token")
        .to_owned();

    let old_device = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me")
                .header(header::COOKIE, &cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_device.status(), StatusCode::UNAUTHORIZED);
    let old_device_body = response_json(old_device).await;
    assert!(old_device_body["message"]
        .as_str()
        .unwrap()
        .contains("Вы вошли с другого устройства"));

    let unactivated_voting_exchange = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token_five.clone()}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unactivated_voting_exchange.status(), StatusCode::CONFLICT);

    let activated_at_after_reentry: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT activated_at FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
    )
    .bind(&campaign_id)
    .fetch_one(&pool)
    .await
    .expect("read activation timestamp after re-entry");
    assert_eq!(activated_at_after_reentry, activated_at_before_reentry);

    let submit_during_voting = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_four)
                .header("x-csrf-token", &csrf_four)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "surname": "Козлов",
                        "first_name": "Козьма",
                        "message": "Опоздавшее поздравление"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_during_voting.status(), StatusCode::CONFLICT);

    let event_count_before_like: i64 =
        sqlx::query_scalar("SELECT count(*) FROM event_outbox WHERE campaign_id = $1")
            .bind(&campaign_id)
            .fetch_one(&pool)
            .await
            .expect("count campaign realtime events before like");

    let like = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/greetings/{target_id}/like"))
                .header(header::COOKIE, &cookies_two)
                .header("x-csrf-token", &csrf_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(like.status(), StatusCode::OK);
    assert_eq!(response_json(like).await, json!({"liked": true}));
    let event_count_after_like: i64 =
        sqlx::query_scalar("SELECT count(*) FROM event_outbox WHERE campaign_id = $1")
            .bind(&campaign_id)
            .fetch_one(&pool)
            .await
            .expect("count campaign realtime events after like");
    assert_eq!(
        event_count_after_like, event_count_before_like,
        "likes must not publish realtime/outbox events"
    );

    let self_like = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/greetings/{target_id}/like"))
                .header(header::COOKIE, &reentry_cookies)
                .header("x-csrf-token", &reentry_csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(self_like.status(), StatusCode::CONFLICT);

    let liked_greetings = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(liked_greetings.status(), StatusCode::OK);
    let liked_body = response_json(liked_greetings).await;
    assert_eq!(liked_body["phase"], "voting");
    let liked_target = liked_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == target_id)
        .expect("target greeting appears in anonymous voting projection");
    assert_eq!(liked_target["liked_by_me"], true);
    assert!(liked_target.get("like_count").is_none());
    assert!(liked_target.get("surname").is_none());
    assert!(liked_target.get("first_name").is_none());
    assert!(liked_target.get("display_name").is_none());
    assert!(liked_target.get("avatar_url").is_none());
    assert!(liked_target["id"].as_str().unwrap().len() == 36);
    assert!(liked_target.get("slot_number").is_none());

    let leaderboard_during_voting = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/leaderboard")
                .header(header::COOKIE, &cookies_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(leaderboard_during_voting.status(), StatusCode::CONFLICT);

    sqlx::query("UPDATE campaigns SET phase = 'presentation' WHERE id = $1")
        .bind(&campaign_id)
        .execute(&pool)
        .await
        .expect("advance isolated campaign to presentation phase");

    let presentation_reentry = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token.clone()}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(presentation_reentry.status(), StatusCode::OK);
    let presentation_reentry_cookies = cookie_header(&presentation_reentry);
    let presentation_reentry_body = response_json(presentation_reentry).await;
    let presentation_csrf = presentation_reentry_body["csrf_token"]
        .as_str()
        .expect("presentation re-entry CSRF token")
        .to_owned();
    let old_voting_device = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me")
                .header(header::COOKIE, &reentry_cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_voting_device.status(), StatusCode::UNAUTHORIZED);

    let unactivated_presentation_exchange = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token_five.clone()}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        unactivated_presentation_exchange.status(),
        StatusCode::CONFLICT
    );

    let like_during_presentation = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/greetings/{target_id}/like"))
                .header(header::COOKIE, &cookies_two)
                .header("x-csrf-token", &csrf_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(like_during_presentation.status(), StatusCode::CONFLICT);

    let presentation_greetings = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(presentation_greetings.status(), StatusCode::OK);
    let presentation_body = response_json(presentation_greetings).await;
    assert_eq!(presentation_body["phase"], "presentation");
    let presentation_target = presentation_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == target_id)
        .expect("target greeting appears in presentation projection");
    assert_eq!(presentation_target["like_count"], 1);
    assert_eq!(presentation_target["author"]["surname"], "Иванов");

    // Reuse slot 1 in a second campaign and prove the HTTP read model stays scoped.
    sqlx::query(
        "INSERT INTO invitations (campaign_id, slot_number, token_hash) VALUES ($1, 1, $2)",
    )
    .bind(&other_campaign_id)
    .bind(&token_three_hash)
    .execute(&pool)
    .await
    .expect("create invitation in second campaign");

    let exchange_three = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token_three}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(exchange_three.status(), StatusCode::OK);
    let cookies_three = cookie_header(&exchange_three);
    let exchange_three_body = response_json(exchange_three).await;
    assert_eq!(exchange_three_body["subject_id"], "1");
    let csrf_three = exchange_three_body["csrf_token"]
        .as_str()
        .expect("second campaign CSRF token")
        .to_owned();

    let submit_three = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_three)
                .header("x-csrf-token", &csrf_three)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "surname": "Сидоров",
                        "first_name": "Сидор",
                        "message": "Поздравление из другой кампании"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submit_three.status(), StatusCode::CREATED);

    let first_campaign_greetings = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_two)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first_campaign_greetings.status(), StatusCode::OK);
    let first_campaign_body = response_json(first_campaign_greetings).await;
    assert_eq!(first_campaign_body["phase"], "presentation");
    assert_eq!(first_campaign_body["items"].as_array().unwrap().len(), 2);
    assert!(first_campaign_body["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|greeting| greeting["author"]["surname"] != "Сидоров"));

    let second_campaign_greetings = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/greetings")
                .header(header::COOKIE, &cookies_three)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(second_campaign_greetings.status(), StatusCode::OK);
    let second_campaign_body = response_json(second_campaign_greetings).await;
    assert_eq!(second_campaign_body["phase"], "writing");
    assert_eq!(second_campaign_body["items"].as_array().unwrap().len(), 1);
    assert_eq!(second_campaign_body["items"][0]["ornament_number"], 1);
    assert_eq!(
        second_campaign_body["items"][0]["message"],
        "Поздравление из другой кампании"
    );
    assert!(second_campaign_body["items"][0].get("surname").is_none());

    let missing_csrf = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/logout")
                .header(header::COOKIE, &presentation_reentry_cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);

    let logout = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/logout")
                .header(header::COOKIE, &presentation_reentry_cookies)
                .header("x-csrf-token", &presentation_csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);

    let after_logout = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/me")
                .header(header::COOKIE, &presentation_reentry_cookies)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(after_logout.status(), StatusCode::UNAUTHORIZED);

    let replay = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token.clone()}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::OK);
    let replay_body = response_json(replay).await;
    assert_eq!(replay_body["subject_id"], "1");

    // Revoked session rows may be pruned by the router's hourly cleanup task.
    // The durable invitation counter, unlike session history, must retain every exchange.
    let entry_count: i32 = sqlx::query_scalar(
        "SELECT entry_count FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
    )
    .bind(&campaign_id)
    .fetch_one(&pool)
    .await
    .expect("read persisted invitation entry count");
    assert_eq!(
        entry_count, 4,
        "every successful exchange must increment the durable entry counter"
    );
    let active_session_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_sessions \
         WHERE campaign_id = $1 AND participant_number = 1 AND revoked_at IS NULL",
    )
    .bind(&campaign_id)
    .fetch_one(&pool)
    .await
    .expect("read active participant sessions");
    assert_eq!(
        active_session_count, 1,
        "only the latest participant session remains active"
    );

    sqlx::query("DELETE FROM campaigns WHERE id IN ($1, $2)")
        .bind(&campaign_id)
        .bind(&other_campaign_id)
        .execute(&pool)
        .await
        .expect("remove isolated test campaigns");
    let _ = fs::remove_dir_all(avatar_dir);
}

#[tokio::test]
#[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
async fn admin_phase_advance_http_enforces_csrf_and_serializes_concurrent_requests() {
    use christmas_greetings::postgres::store::NewAdminSession;
    use chrono::{Duration, Utc};

    let pool = PgPoolConfig::from_env()
        .expect("DATABASE_URL must be configured")
        .connect_and_verify()
        .await
        .expect("PostgreSQL 18 schema must be migrated");
    let store = PgStore::new(pool.clone());
    let suffix = unique_suffix();
    let campaign_id = format!("phase-http-{suffix}");
    let insufficient_id = format!("phase-http-insufficient-{suffix}");
    let final_id = format!("phase-http-final-{suffix}");
    let avatar_dir = std::env::temp_dir().join(format!("congratis-phase-http-{suffix}"));
    let config = Config {
        host: "127.0.0.1".to_owned(),
        port: 0,
        avatar_dir: avatar_dir.to_string_lossy().into_owned(),
        cookie_secure: false,
        admin_username: "admin".to_owned(),
        admin_password_hash: "unused-test-hash".to_owned(),
        trust_proxy: false,
    };

    for (id, phase, greeting_count) in [
        (&campaign_id, "writing", 3_i16),
        (&insufficient_id, "writing", 2_i16),
        (&final_id, "presentation", 3_i16),
    ] {
        sqlx::query("INSERT INTO campaigns (id, name, phase) VALUES ($1, $2, $3)")
            .bind(id)
            .bind("HTTP phase advance test")
            .bind(phase)
            .execute(&pool)
            .await
            .expect("create isolated phase campaign");

        for slot in 1_i16..=greeting_count {
            let token_hash = crate::shared::crypto::digest(&format!("{id}-{slot}"));
            sqlx::query(
                "INSERT INTO invitations (campaign_id, slot_number, token_hash, activated_at) \
                 VALUES ($1, $2, $3, now())",
            )
            .bind(id)
            .bind(slot)
            .bind(token_hash)
            .execute(&pool)
            .await
            .expect("create phase invitation");
            sqlx::query(
                "INSERT INTO greetings (campaign_id, slot_number, surname, first_name, message) \
                 VALUES ($1, $2, 'Test', 'Participant', 'A test greeting')",
            )
            .bind(id)
            .bind(slot)
            .execute(&pool)
            .await
            .expect("create phase greeting");
        }
    }

    let raw_session = format!(
        "{:064x}",
        suffix.bytes().fold(0_u128, |acc, byte| acc
            .wrapping_mul(257)
            .wrapping_add(byte as u128))
    );
    let raw_csrf = format!(
        "{:064x}",
        suffix.bytes().rev().fold(0_u128, |acc, byte| acc
            .wrapping_mul(263)
            .wrapping_add(byte as u128))
    );
    let now = Utc::now();
    let admin_session = NewAdminSession {
        id: crate::shared::crypto::digest(&raw_session),
        admin_subject: "admin".to_owned(),
        csrf_hash: crate::shared::crypto::digest(&raw_csrf),
        created_at: now,
        expires_at: now + Duration::hours(1),
    };
    store
        .create_admin_session(&admin_session)
        .await
        .expect("create HTTP test admin session");

    let router = app::build_router(store, &config)
        .await
        .expect("build production Axum router");
    let cookies = format!("congratis_session={raw_session}; congratis_csrf={raw_csrf}");

    let missing_csrf = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/campaigns/{campaign_id}/phase/advance"))
                .header(header::COOKIE, format!("congratis_session={raw_session}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"expected_phase":"writing"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_csrf.status(), StatusCode::FORBIDDEN);

    let advance_request = |id: &str| {
        Request::builder()
            .method("POST")
            .uri(format!("/api/admin/campaigns/{id}/phase/advance"))
            .header(header::COOKIE, &cookies)
            .header("x-csrf-token", &raw_csrf)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({"expected_phase":"writing"}).to_string()))
            .unwrap()
    };
    let (first, second) = tokio::join!(
        router.clone().oneshot(advance_request(&campaign_id)),
        router.clone().oneshot(advance_request(&campaign_id)),
    );
    let first = first.unwrap();
    let second = second.unwrap();
    let statuses = [first.status(), second.status()];
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::OK)
            .count(),
        1
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|status| **status == StatusCode::CONFLICT)
            .count(),
        1
    );

    let (success, mismatch) = if statuses[0] == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    let success_body = response_json(success).await;
    assert_eq!(success_body["campaign_id"], campaign_id);
    assert_eq!(success_body["previous_phase"], "writing");
    assert_eq!(success_body["phase"], "voting");

    assert_eq!(response_json(mismatch).await["code"], "PHASE_MISMATCH");

    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM event_outbox WHERE campaign_id = $1 AND event_type = 'phase_changed'",
    )
    .bind(&campaign_id)
    .fetch_one(&pool)
    .await
    .expect("count concurrent phase events");
    assert_eq!(events, 1);

    let insufficient = router
        .clone()
        .oneshot(advance_request(&insufficient_id))
        .await
        .unwrap();
    assert_eq!(insufficient.status(), StatusCode::CONFLICT);
    let insufficient_body = response_json(insufficient).await;
    assert_eq!(insufficient_body["code"], "NOT_ENOUGH_GREETINGS");
    assert_eq!(insufficient_body["details"]["required"], 3);
    assert_eq!(insufficient_body["details"]["actual"], 2);

    let already_final = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/admin/campaigns/{final_id}/phase/advance"))
                .header(header::COOKIE, &cookies)
                .header("x-csrf-token", &raw_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"expected_phase":"presentation"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(already_final.status(), StatusCode::CONFLICT);
    assert_eq!(response_json(already_final).await["code"], "ALREADY_FINAL");

    sqlx::query("DELETE FROM event_outbox WHERE campaign_id = ANY($1)")
        .bind(vec![
            campaign_id.clone(),
            insufficient_id.clone(),
            final_id.clone(),
        ])
        .execute(&pool)
        .await
        .expect("remove phase HTTP outbox events");
    sqlx::query("DELETE FROM auth_sessions WHERE id = $1")
        .bind(&admin_session.id)
        .execute(&pool)
        .await
        .expect("remove phase HTTP admin session");
    sqlx::query("DELETE FROM campaigns WHERE id = ANY($1)")
        .bind(vec![campaign_id, insufficient_id, final_id])
        .execute(&pool)
        .await
        .expect("remove phase HTTP campaigns");
    let _ = fs::remove_dir_all(avatar_dir);
}

#[tokio::test]
#[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
async fn session_revocation_sse_is_targeted_revalidated_and_closed() {
    use christmas_greetings::postgres::store::NewAdminSession;
    use chrono::{Duration as ChronoDuration, Utc};

    let pool = PgPoolConfig::from_env()
        .expect("DATABASE_URL must be configured")
        .connect_and_verify()
        .await
        .expect("PostgreSQL 18 schema must be migrated");
    let store = PgStore::new(pool.clone());
    let suffix = unique_suffix();
    let campaign_id = format!("session-sse-{suffix}");
    let avatar_dir = std::env::temp_dir().join(format!("session-sse-avatars-{suffix}"));
    let config = Config {
        host: "127.0.0.1".to_owned(),
        port: 0,
        avatar_dir: avatar_dir.to_string_lossy().into_owned(),
        cookie_secure: false,
        admin_username: "admin".to_owned(),
        admin_password_hash: "unused-test-hash".to_owned(),
        trust_proxy: false,
    };

    let token_one = format!("{:0<64}", hex::encode(format!("{suffix}-one").as_bytes()));
    let token_two = format!("{:0<64}", hex::encode(format!("{suffix}-two").as_bytes()));
    sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
        .bind(&campaign_id)
        .bind("Session revocation SSE test")
        .execute(&pool)
        .await
        .expect("create isolated SSE campaign");
    for (slot, token) in [(1_i16, &token_one), (2_i16, &token_two)] {
        sqlx::query(
            "INSERT INTO invitations (campaign_id, slot_number, token_hash) VALUES ($1, $2, $3)",
        )
        .bind(&campaign_id)
        .bind(slot)
        .bind(crate::shared::crypto::digest(token))
        .execute(&pool)
        .await
        .expect("create isolated SSE invitation");
    }

    let admin_cookie_secret = format!("{:064x}", suffix.len() as u128 + 0xabc);
    let admin_csrf_secret = format!("{:064x}", suffix.len() as u128 + 0xdef);
    let admin_session = NewAdminSession {
        id: crate::shared::crypto::digest(&admin_cookie_secret),
        admin_subject: format!("sse-admin-{suffix}"),
        csrf_hash: crate::shared::crypto::digest(&admin_csrf_secret),
        created_at: Utc::now(),
        expires_at: Utc::now() + ChronoDuration::hours(1),
    };
    store
        .create_admin_session(&admin_session)
        .await
        .expect("create isolated SSE admin session");

    let router = app::build_router(store, &config)
        .await
        .expect("build production Axum router");

    let exchange = |token: &str| {
        router.clone().oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/auth/participant/exchange")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"token": token}).to_string()))
                .unwrap(),
        )
    };
    let first = exchange(&token_one).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let old_cookie = cookie_header(&first);
    let old_session_id = crate::shared::crypto::digest(
        old_cookie
            .split('=')
            .nth(1)
            .expect("participant cookie value")
            .split(';')
            .next()
            .expect("participant cookie secret"),
    );

    let second = exchange(&token_two).await.unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let other_cookie = cookie_header(&second);

    let sse_request = |cookie: &str| {
        Request::builder()
            .uri("/api/events")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap()
    };
    let old_sse = router
        .clone()
        .oneshot(sse_request(&old_cookie))
        .await
        .unwrap();
    assert_eq!(old_sse.status(), StatusCode::OK);
    let other_sse = router
        .clone()
        .oneshot(sse_request(&other_cookie))
        .await
        .unwrap();
    assert_eq!(other_sse.status(), StatusCode::OK);
    let admin_cookie = format!("congratis_session={admin_cookie_secret}");
    let admin_sse = router
        .clone()
        .oneshot(sse_request(&admin_cookie))
        .await
        .unwrap();
    assert_eq!(admin_sse.status(), StatusCode::OK);

    // Re-entering slot 1 revokes exactly the session whose stream is already subscribed.
    let replacement = exchange(&token_one).await.unwrap();
    assert_eq!(replacement.status(), StatusCode::OK);
    let replacement_cookie = cookie_header(&replacement);

    let mut old_stream = old_sse.into_body().into_data_stream();
    let old_frame = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let chunk = old_stream
                .next()
                .await
                .expect("revoked SSE stream should emit an event")
                .expect("valid SSE body chunk");
            let frame = String::from_utf8_lossy(&chunk).into_owned();
            if frame.contains("event: session_revoked") {
                break frame;
            }
        }
    })
    .await
    .expect("targeted revocation should reach the previous session");
    assert!(old_frame.contains(&old_session_id));
    assert!(old_frame.contains("reason"));
    let stream_end = tokio::time::timeout(Duration::from_secs(1), old_stream.next())
        .await
        .expect("revocation stream should terminate promptly");
    assert!(stream_end.is_none(), "revocation must close the SSE stream");

    for (label, response) in [("other participant", other_sse), ("admin", admin_sse)] {
        let mut stream = response.into_body().into_data_stream();
        let targeted_event = tokio::time::timeout(Duration::from_millis(300), async {
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.expect("valid SSE body chunk");
                if String::from_utf8_lossy(&chunk).contains("event: session_revoked") {
                    return true;
                }
            }
            false
        })
        .await;
        assert!(
            !matches!(targeted_event, Ok(true)),
            "{label} must not receive another participant's targeted revocation"
        );
    }

    let revoked_reconnect = router
        .clone()
        .oneshot(sse_request(&old_cookie))
        .await
        .unwrap();
    assert_eq!(
        revoked_reconnect.status(),
        StatusCode::UNAUTHORIZED,
        "a reconnect after revocation must fail the database session check"
    );

    // Overflow the bounded broadcast receiver while this replacement stream is idle.
    let replacement_sse = router
        .clone()
        .oneshot(sse_request(&replacement_cookie))
        .await
        .unwrap();
    assert_eq!(replacement_sse.status(), StatusCode::OK);
    let queued_ids: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO event_outbox (campaign_id, event_type, payload) \
         SELECT $1, 'greeting_submitted', jsonb_build_object('campaign_id', $1, 'ornament_number', n) \
         FROM generate_series(1, 300) AS n RETURNING id",
    )
    .bind(&campaign_id)
    .fetch_all(&pool)
    .await
    .expect("enqueue events to exercise SSE lag recovery");
    let mut replacement_stream = replacement_sse.into_body().into_data_stream();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let dispatched: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM event_outbox WHERE id = ANY($1) AND dispatched_at IS NOT NULL",
            )
            .bind(&queued_ids)
            .fetch_one(&pool)
            .await
            .expect("check outbox dispatch progress");
            if dispatched == queued_ids.len() as i64 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("dispatcher should drain queued events");
    let lag_frame = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let chunk = replacement_stream
                .next()
                .await
                .expect("active SSE stream should recover after lag")
                .expect("valid SSE body chunk");
            let frame = String::from_utf8_lossy(&chunk).into_owned();
            if frame.contains("event: resync") {
                break frame;
            }
        }
    })
    .await
    .expect("lagged SSE receiver should emit a resync event");
    assert!(lag_frame.contains("event: resync"));

    sqlx::query("DELETE FROM event_outbox WHERE campaign_id = $1")
        .bind(&campaign_id)
        .execute(&pool)
        .await
        .expect("remove isolated SSE outbox events");
    sqlx::query("DELETE FROM auth_sessions WHERE id = $1")
        .bind(&admin_session.id)
        .execute(&pool)
        .await
        .expect("remove isolated SSE admin session");
    sqlx::query("DELETE FROM campaigns WHERE id = $1")
        .bind(&campaign_id)
        .execute(&pool)
        .await
        .expect("remove isolated SSE campaign");
    let _ = fs::remove_dir_all(avatar_dir);
}
