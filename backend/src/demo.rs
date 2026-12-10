use chrono::{Duration, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::hash_password,
    error::AppResult,
    notifications::{handle_assignment_transition_tx, AssignmentTransition, InAppDbSink},
    routes::sprints::recalculate_active_sprint_snapshot,
};

pub const DEMO_USER_EMAIL: &str = "ashlar@example.com";
pub const DEMO_USER_PASSWORD: &str = "ashlarexample";
pub const DEMO_USER_DISPLAY_NAME: &str = "Ashlar Demo";
pub const DEMO_ORG_NAME: &str = "Ashlar Demo Studio";
pub const DEMO_ORG_SLUG: &str = "ashlar-demo-studio";

// Deterministic advisory lock key for serializing demo seeding/resetting.
const DEMO_SEED_LOCK_KEY: i64 = 0x4153_484C_4152_0002;

struct SeedItem<'a> {
    col_idx: usize,
    item_type: &'a str,
    title: &'a str,
    description: &'a str,
    priority: &'a str,
    severity: Option<&'a str>,
    build_version: Option<&'a str>,
    story_points: Option<i32>,
    deal_value_cents: Option<i64>,
    deal_contact: Option<&'a str>,
    linked_feedback: &'a [(&'a str, &'a str, &'a str)],
}

/// Idempotently seeds the local `"Ashlar Demo Studio"` workspace and
/// `ashlar@example.com` user strictly scoped to that organization.
/// Safe to invoke across restarts without duplicating boards, sprints, or items.
pub async fn seed_demo_workspace_if_needed(pool: &PgPool) -> AppResult<()> {
    let password_hash = hash_password(DEMO_USER_PASSWORD.to_string()).await?;

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(DEMO_SEED_LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    let org_id = ensure_demo_org(&mut tx).await?;
    let user_id = ensure_demo_user(&mut tx, &password_hash).await?;
    ensure_demo_exclusive_membership(&mut tx, org_id, user_id).await?;

    let board_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM boards WHERE organization_id = $1")
            .bind(org_id)
            .fetch_one(&mut *tx)
            .await?;

    if board_count == 0 {
        populate_demo_org_data(&mut tx, org_id, user_id).await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Wipes ONLY `"Ashlar Demo Studio"` boards/data and re-seeds the canonical demo dataset.
/// Preserves the demo user account and active sessions while leaving every other org untouched.
pub async fn reset_demo_workspace(
    pool: &PgPool,
    demo_org_id: Uuid,
    demo_user_id: Uuid,
) -> AppResult<usize> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(DEMO_SEED_LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    // Delete ONLY demo organization data; ON DELETE CASCADE clears columns, sprints,
    // sprint_daily_snapshots, items, feedback_entries, board_intake_tokens, and team_members.
    sqlx::query("DELETE FROM boards WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM teams WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM notifications WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM organization_events WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM organization_invites WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;

    populate_demo_org_data(&mut tx, demo_org_id, demo_user_id).await?;

    tx.commit().await?;
    Ok(2)
}

async fn ensure_demo_org(tx: &mut Transaction<'_, Postgres>) -> AppResult<Uuid> {
    if let Some(id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM organizations WHERE slug = $1")
        .bind(DEMO_ORG_SLUG)
        .fetch_optional(&mut **tx)
        .await?
    {
        return Ok(id);
    }

    let org_id = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, name, slug) VALUES ($1, $2, $3)")
        .bind(org_id)
        .bind(DEMO_ORG_NAME)
        .bind(DEMO_ORG_SLUG)
        .execute(&mut **tx)
        .await?;
    Ok(org_id)
}

async fn ensure_demo_user(
    tx: &mut Transaction<'_, Postgres>,
    password_hash: &str,
) -> AppResult<Uuid> {
    if let Some(id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1")
        .bind(DEMO_USER_EMAIL)
        .fetch_optional(&mut **tx)
        .await?
    {
        return Ok(id);
    }

    let user_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO users (id, email, password_hash, display_name)
        VALUES ($1, $2, $3, $4)
        "#,
    )
    .bind(user_id)
    .bind(DEMO_USER_EMAIL)
    .bind(password_hash)
    .bind(DEMO_USER_DISPLAY_NAME)
    .execute(&mut **tx)
    .await?;
    Ok(user_id)
}

async fn ensure_demo_exclusive_membership(
    tx: &mut Transaction<'_, Postgres>,
    demo_org_id: Uuid,
    demo_user_id: Uuid,
) -> AppResult<()> {
    // Enforce invariant: demo user belongs ONLY to Ashlar Demo Studio.
    sqlx::query(
        r#"
        DELETE FROM organization_members
        WHERE user_id = $1 AND organization_id <> $2
        "#,
    )
    .bind(demo_user_id)
    .bind(demo_org_id)
    .execute(&mut **tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO organization_members (organization_id, user_id, role)
        VALUES ($1, $2, 'owner')
        ON CONFLICT (organization_id, user_id) DO UPDATE SET role = 'owner'
        "#,
    )
    .bind(demo_org_id)
    .bind(demo_user_id)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

async fn populate_demo_org_data(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    user_id: Uuid,
) -> AppResult<()> {
    let (gameplay_team_id, art_team_id) = seed_demo_teams(tx, org_id, user_id).await?;
    seed_game_dev_board(tx, org_id, user_id, gameplay_team_id, art_team_id).await?;
    seed_biz_dev_board(tx, org_id, user_id).await?;
    Ok(())
}

async fn seed_demo_teams(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    user_id: Uuid,
) -> AppResult<(Uuid, Uuid)> {
    let gameplay_id = Uuid::new_v4();
    let art_id = Uuid::new_v4();

    for (team_id, name, desc) in [
        (
            gameplay_id,
            "Gameplay Engineering",
            "Core combat, physics, performance, and build stability",
        ),
        (
            art_id,
            "Art & Audio",
            "Environment shaders, UI polish, and FMOD soundscapes",
        ),
    ] {
        sqlx::query(
            r#"
            INSERT INTO teams (id, organization_id, name, description, leader_user_id)
            VALUES ($1, $2, $3, $4, $5)
            "#,
        )
        .bind(team_id)
        .bind(org_id)
        .bind(name)
        .bind(desc)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO team_members (team_id, organization_id, user_id)
            VALUES ($1, $2, $3)
            ON CONFLICT (team_id, user_id) DO NOTHING
            "#,
        )
        .bind(team_id)
        .bind(org_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    }

    Ok((gameplay_id, art_id))
}

async fn seed_game_dev_board(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    user_id: Uuid,
    gameplay_team_id: Uuid,
    art_team_id: Uuid,
) -> AppResult<()> {
    let board_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO boards (id, organization_id, name, description, gamification_enabled)
        VALUES ($1, $2, $3, $4, true)
        "#,
    )
    .bind(board_id)
    .bind(org_id)
    .bind("Clockwork Orchard — Alpha")
    .bind("Core alpha gameplay loop, playtest bug triage, and sprint burndown")
    .execute(&mut **tx)
    .await?;

    let col_defs = [
        ("Backlog", 0, false),
        ("In Progress", 1, false),
        ("Playtest QA", 2, false),
        ("Done", 3, true),
    ];
    let mut col_ids = Vec::with_capacity(col_defs.len());
    for (name, pos, is_done) in col_defs {
        let col_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO columns (id, board_id, organization_id, name, position, is_done_column)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(col_id)
        .bind(board_id)
        .bind(org_id)
        .bind(name)
        .bind(pos)
        .bind(is_done)
        .execute(&mut **tx)
        .await?;
        col_ids.push((col_id, is_done));
    }

    let today = Utc::now().date_naive();
    let start_date = today - Duration::days(6);
    let end_date = today + Duration::days(7); // 14 calendar days inclusive

    let sprint_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO sprints (id, organization_id, board_id, name, goal, status, start_date, end_date)
        VALUES ($1, $2, $3, $4, $5, 'active', $6, $7)
        "#,
    )
    .bind(sprint_id)
    .bind(org_id)
    .bind(board_id)
    .bind("Sprint 4 — Alpha Vertical Slice")
    .bind("Stabilize orchard combat loop, resolve top playtest blockers, and lock v0.4.2-alpha")
    .bind(start_date)
    .bind(end_date)
    .execute(&mut **tx)
    .await?;

    // 11 realistic tasks & bugs (42 total points: 22 completed in Done, 20 remaining across Backlog/In Progress/QA)
    let items: &[SeedItem<'_>] = &[
        // Backlog (col 0) — 6 pts
        SeedItem {
            col_idx: 0,
            item_type: "bug",
            title: "Tooltip overlaps inventory slots at 1280x720",
            description:
                "Hovering seed packets near the right screen edge clips the item stat card.",
            priority: "low",
            severity: Some("minor"),
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(2),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 0,
            item_type: "task",
            title: "Add high-contrast reticle option in accessibility menu",
            description: "Provide brass and white outline reticle presets for low-vision players.",
            priority: "medium",
            severity: None,
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(4),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
        // In Progress (col 1) — 8 pts
        SeedItem {
            col_idx: 1,
            item_type: "bug",
            title: "Frame drop below 20 FPS during autumn leaf storm",
            description:
                "Instanced foliage particle count spikes GPU frametime on integrated GPUs.",
            priority: "critical",
            severity: Some("blocker"),
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(5),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[
                (
                    "playtest",
                    "moss_runner",
                    "FPS tanks to 15 whenever autumn wind triggers",
                ),
                (
                    "discord",
                    "kestrel#402",
                    "Stuttering hard in the eastern orchard during storm",
                ),
                (
                    "playtest",
                    "gearwright",
                    "Heavy slowdown on Steam Deck during leaf event",
                ),
                (
                    "email",
                    "qa-partner@indie.example",
                    "Frametime spike >50ms in leaf storm shader",
                ),
            ],
        },
        SeedItem {
            col_idx: 1,
            item_type: "task",
            title: "Wire dynamic weather ambient tracks into FMOD bank",
            description:
                "Crossfade rain, wind, and greenhouse chimes smoothly across zone boundaries.",
            priority: "high",
            severity: None,
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(3),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
        // Playtest QA (col 2) — 6 pts
        SeedItem {
            col_idx: 2,
            item_type: "bug",
            title: "Camera clips through greenhouse roof on zoom-out",
            description: "Max orthographic zoom intersects upper glass truss colliders.",
            priority: "high",
            severity: Some("major"),
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(3),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[
                (
                    "playtest",
                    "fern_dev",
                    "Zooming out inside greenhouse hides the player under glass",
                ),
                (
                    "discord",
                    "cider_fox",
                    "Greenhouse camera ceiling clip reproducible every time",
                ),
            ],
        },
        SeedItem {
            col_idx: 2,
            item_type: "task",
            title: "Verify orchard boss phase-2 telegraph timing",
            description: "Confirm parry window feels fair at both 60Hz and 120Hz tick rates.",
            priority: "medium",
            severity: None,
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(3),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
        // Done (col 3) — 22 pts
        SeedItem {
            col_idx: 3,
            item_type: "task",
            title: "Implement clockwork watering-can physics",
            description: "Pressure gauge now depletes smoothly and refills at brass cisterns.",
            priority: "high",
            severity: None,
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(5),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 3,
            item_type: "bug",
            title: "Fix gear-wheel audio loop persisting after pause",
            description: "Pause menu now suspends diegetic mill audio bus cleanly.",
            priority: "medium",
            severity: Some("major"),
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(3),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[
                (
                    "playtest",
                    "tinker_bell",
                    "Mill gear clanking keeps playing while paused",
                ),
                (
                    "discord",
                    "sable_owl",
                    "Audio loop doesn't stop on Escape menu",
                ),
            ],
        },
        SeedItem {
            col_idx: 3,
            item_type: "task",
            title: "Add controller remapping presets for Steam Deck",
            description: "Shipped default and left-handed bumper bindings with glyph prompts.",
            priority: "medium",
            severity: None,
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(5),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 3,
            item_type: "bug",
            title: "Resolve save-slot corruption on quick-exit",
            description: "Atomic write-and-rename prevents truncated JSON save files.",
            priority: "critical",
            severity: Some("blocker"),
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(5),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[
                (
                    "playtest",
                    "orchard_tester",
                    "Alt+F4 during save wiped slot 1",
                ),
                (
                    "discord",
                    "mira_k",
                    "Lost 2 hours of progress after power blink",
                ),
                (
                    "email",
                    "playtester88@example.org",
                    "Corrupt save file on immediate quit",
                ),
            ],
        },
        SeedItem {
            col_idx: 3,
            item_type: "task",
            title: "Polish harvest particle shaders in twilight biome",
            description: "Tuned golden pollen bloom to keep foreground silhouettes crisp.",
            priority: "low",
            severity: None,
            build_version: Some("v0.4.2-alpha"),
            story_points: Some(4),
            deal_value_cents: None,
            deal_contact: None,
            linked_feedback: &[],
        },
    ];

    let sink = InAppDbSink;
    let mut col_positions = [0i32; 4];
    for (idx, item) in items.iter().enumerate() {
        let (col_id, is_done) = col_ids[item.col_idx];
        let pos = col_positions[item.col_idx];
        col_positions[item.col_idx] += 1;

        // Assign sample teams: Backlog items (idx 0 & 1) remain unassigned to an individual
        // so they populate the Team Triage Queue and leader notifications out of the box.
        let (assignee_team_id, assignee_user_id) = match idx {
            0 => (Some(art_team_id), None),
            1 => (Some(gameplay_team_id), None),
            2 | 4 | 5 => (Some(gameplay_team_id), Some(user_id)),
            3 => (Some(art_team_id), Some(user_id)),
            _ => (None, if is_done { Some(user_id) } else { None }),
        };

        let item_id = Uuid::new_v4();
        let feedback_count = item.linked_feedback.len() as i32;
        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, sprint_id,
                assignee_user_id, assignee_team_id, item_type, title,
                description, priority, severity, build_version, story_points,
                deal_value_cents, deal_contact, position, feedback_count,
                created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9,
                $10, $11, $12, $13, $14,
                $15, $16, $17, $18,
                $19, CASE WHEN $20 THEN now() - interval '1 day' ELSE NULL END
            )
            "#,
        )
        .bind(item_id)
        .bind(org_id)
        .bind(board_id)
        .bind(col_id)
        .bind(sprint_id)
        .bind(assignee_user_id)
        .bind(assignee_team_id)
        .bind(item.item_type)
        .bind(item.title)
        .bind(item.description)
        .bind(item.priority)
        .bind(item.severity)
        .bind(item.build_version)
        .bind(item.story_points)
        .bind(item.deal_value_cents)
        .bind(item.deal_contact)
        .bind(pos)
        .bind(feedback_count)
        .bind(user_id)
        .bind(is_done)
        .execute(&mut **tx)
        .await?;

        if assignee_team_id.is_some() && assignee_user_id.is_none() {
            handle_assignment_transition_tx(
                tx,
                &sink,
                AssignmentTransition {
                    organization_id: org_id,
                    board_id,
                    item_id,
                    item_title: item.title,
                    actor_user_id: user_id,
                    actor_display_name: DEMO_USER_DISPLAY_NAME,
                    prev_team_id: None,
                    prev_user_id: None,
                    next_team_id: assignee_team_id,
                    next_user_id: None,
                },
            )
            .await?;
        }

        for (source, reporter, summary) in item.linked_feedback {
            sqlx::query(
                r#"
                INSERT INTO feedback_entries (
                    id, organization_id, board_id, linked_item_id, status,
                    source, reporter_label, summary
                )
                VALUES ($1, $2, $3, $4, 'linked', $5, $6, $7)
                "#,
            )
            .bind(Uuid::new_v4())
            .bind(org_id)
            .bind(board_id)
            .bind(item_id)
            .bind(*source)
            .bind(*reporter)
            .bind(*summary)
            .execute(&mut **tx)
            .await?;
        }
    }

    // Seed 6 prior historical days of sprint_daily_snapshots, then recalculate today (7th day) live.
    let history = [
        (6, 42, 42, 11, 11),
        (5, 42, 38, 11, 10),
        (4, 42, 33, 11, 9),
        (3, 42, 33, 11, 9),
        (2, 42, 28, 11, 8),
        (1, 42, 25, 11, 7),
    ];
    for (days_ago, total_pts, rem_pts, total_items, rem_items) in history {
        sqlx::query(
            r#"
            INSERT INTO sprint_daily_snapshots (
                sprint_id, organization_id, snapshot_date,
                total_points, remaining_points, total_items, remaining_items
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(sprint_id)
        .bind(org_id)
        .bind(today - Duration::days(days_ago))
        .bind(total_pts)
        .bind(rem_pts)
        .bind(total_items)
        .bind(rem_items)
        .execute(&mut **tx)
        .await?;
    }
    // 7th snapshot (today) matches live seeded items (42 total, 20 remaining, 11 total, 6 remaining).
    recalculate_active_sprint_snapshot(tx, org_id, sprint_id).await?;

    // 5 untriaged player feedback entries ready to promote or collate in Triage Queue
    let untriaged = [
        (
            "playtest",
            "brass_sprout",
            "Autumn storm drops framerate to single digits near the waterwheel",
            Some("Happened twice on v0.4.2-alpha when rain and falling leaves overlap."),
        ),
        (
            "discord",
            "clockmaker_99",
            "Unable to bind sprint button to Mouse4 on Linux build",
            Some("Keybind screen ignores side mouse buttons completely."),
        ),
        (
            "playtest",
            "rowan_leaf",
            "Seed pouch count resets visually to 0 after entering greenhouse",
            Some("Seeds are still usable, just the HUD badge reads 0 until harvesting."),
        ),
        (
            "email",
            "accessibility-review@example.org",
            "Request for optional screen-shake intensity slider",
            Some("Boss slam shake is intense for motion-sensitive playtesters."),
        ),
        (
            "discord",
            "pip_the_botanist",
            "Crafted copper trellis disappears when rotated against fence",
            Some("Material is consumed but trellis spawns outside playable fence collider."),
        ),
    ];

    for (source, reporter, summary, details) in untriaged {
        sqlx::query(
            r#"
            INSERT INTO feedback_entries (
                id, organization_id, board_id, status, source, reporter_label, summary, details
            )
            VALUES ($1, $2, $3, 'untriaged', $4, $5, $6, $7)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(board_id)
        .bind(source)
        .bind(reporter)
        .bind(summary)
        .bind(details)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

async fn seed_biz_dev_board(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    user_id: Uuid,
) -> AppResult<()> {
    let board_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO boards (id, organization_id, name, description, gamification_enabled)
        VALUES ($1, $2, $3, $4, false)
        "#,
    )
    .bind(board_id)
    .bind(org_id)
    .bind("Publisher & B2B Outreach")
    .bind("Indie publisher pitches, platform showcase deals, and B2B licensing pipeline")
    .execute(&mut **tx)
    .await?;

    let col_defs = [
        ("Leads", 0, false),
        ("Pitched", 1, false),
        ("Negotiation", 2, false),
        ("Closed Won", 3, true),
    ];
    let mut col_ids = Vec::with_capacity(col_defs.len());
    for (name, pos, is_done) in col_defs {
        let col_id = Uuid::new_v4();
        sqlx::query(
            r#"
            INSERT INTO columns (id, board_id, organization_id, name, position, is_done_column)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
        )
        .bind(col_id)
        .bind(board_id)
        .bind(org_id)
        .bind(name)
        .bind(pos)
        .bind(is_done)
        .execute(&mut **tx)
        .await?;
        col_ids.push((col_id, is_done));
    }

    // 7 realistic deal cards with deal_value_cents & deal_contact
    let deals: &[SeedItem<'_>] = &[
        SeedItem {
            col_idx: 0,
            item_type: "deal",
            title: "Northstar Indie Collective — Co-Publishing Intro",
            description:
                "Warm intro via Nordic Game showcase; requesting playable v0.4.2-alpha build.",
            priority: "medium",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(15_000_000),
            deal_contact: Some("henrik@northstar-indie.example"),
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 0,
            item_type: "deal",
            title: "Kestrel Cloud Gaming — Catalog Licensing",
            description: "Non-exclusive streaming catalog slot for Q3 launch window.",
            priority: "low",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(4_500_000),
            deal_contact: Some("partnerships@kestrelcloud.example"),
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 1,
            item_type: "deal",
            title: "Lanternlight Games — Full PC & Console Publishing",
            description:
                "Pitch deck and 20-minute vertical slice delivered; awaiting recoup terms.",
            priority: "high",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(35_000_000),
            deal_contact: Some("claire.cho@lanternlight.example"),
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 1,
            item_type: "deal",
            title: "Hearthstone Audio Collective — Soundtrack Vinyl License",
            description: "Limited physical pressing plus Bandcamp revenue split proposal.",
            priority: "low",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(2_250_000),
            deal_contact: Some("licensing@hearthstone-audio.example"),
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 2,
            item_type: "deal",
            title: "Boreal Platform Fund — Console Port Grant",
            description: "Reviewing milestone payment schedule and 6-month showcase exclusivity.",
            priority: "critical",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(22_000_000),
            deal_contact: Some("devrel-grants@boreal-platform.example"),
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 2,
            item_type: "deal",
            title: "Sakura Localization Studio — JP/KR/ZH-S Package",
            description: "Negotiating word-count cap and post-launch DLC localization rates.",
            priority: "medium",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(3_800_000),
            deal_contact: Some("kenji.sato@sakuraloc.example"),
            linked_feedback: &[],
        },
        SeedItem {
            col_idx: 3,
            item_type: "deal",
            title: "Regional Arts & Interactive Media Prototype Grant",
            description: "Signed and countersigned; first tranche disbursed for Alpha milestone.",
            priority: "high",
            severity: None,
            build_version: None,
            story_points: None,
            deal_value_cents: Some(8_500_000),
            deal_contact: Some("grants@regional-interactive.example"),
            linked_feedback: &[],
        },
    ];

    let mut col_positions = [0i32; 4];
    for deal in deals {
        let (col_id, is_done) = col_ids[deal.col_idx];
        let pos = col_positions[deal.col_idx];
        col_positions[deal.col_idx] += 1;

        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, item_type, title,
                description, priority, deal_value_cents, deal_contact,
                position, created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10,
                $11, $12, CASE WHEN $13 THEN now() - interval '3 days' ELSE NULL END
            )
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(board_id)
        .bind(col_id)
        .bind(deal.item_type)
        .bind(deal.title)
        .bind(deal.description)
        .bind(deal.priority)
        .bind(deal.deal_value_cents)
        .bind(deal.deal_contact)
        .bind(pos)
        .bind(user_id)
        .bind(is_done)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}
