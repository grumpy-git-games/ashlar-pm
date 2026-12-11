use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    auth::{generate_session_token, hash_password},
    communication::{ensure_item_watcher_tx, record_communication_revision_tx, RevisionInsert},
    error::AppResult,
    notifications::{handle_assignment_transition_tx, AssignmentTransition, InAppDbSink},
    routes::{auth::seed_default_item_types_tx, sprints::recalculate_active_sprint_snapshot},
};

pub const DEMO_USER_EMAIL: &str = "ashlar@example.com";
pub const DEMO_USER_PASSWORD: &str = "ashlarexample";
pub const DEMO_USER_DISPLAY_NAME: &str = "Ashlar Demo";
pub const DEMO_ORG_NAME: &str = "Ashlar Demo Studio";
pub const DEMO_ORG_SLUG: &str = "ashlar-demo-studio";

pub const DEMO_TEAMMATES: &[(&str, &str, &str)] = &[
    (
        "maya.lin@demo.ashlar.local",
        "Maya Lin (Tech Director)",
        "admin",
    ),
    (
        "devon.park@demo.ashlar.local",
        "Devon Park (Art Lead)",
        "member",
    ),
    (
        "sam.rivera@demo.ashlar.local",
        "Sam Rivera (Gameplay QA)",
        "member",
    ),
    ("hr.lead@ashlar.demo", "Elena Vance (HR Lead)", "member"),
];

pub fn is_demo_email(email: &str) -> bool {
    let lower = email.trim().to_lowercase();
    lower == DEMO_USER_EMAIL || DEMO_TEAMMATES.iter().any(|(e, _, _)| *e == lower)
}

#[derive(Clone, Copy)]
struct DemoRoster {
    owner_id: Uuid,
    maya_id: Uuid,
    devon_id: Uuid,
    sam_id: Uuid,
    hr_lead_id: Uuid,
}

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
    // Non-loginable random Argon2id password hash for illustrative demo teammates.
    let teammate_password_hash = hash_password(generate_session_token()).await?;

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(DEMO_SEED_LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    let org_id = ensure_demo_org(&mut tx).await?;
    seed_default_item_types_tx(&mut tx, org_id).await?;
    let user_id = ensure_demo_user(&mut tx, &password_hash).await?;
    ensure_demo_exclusive_membership(&mut tx, org_id, user_id).await?;
    let roster = ensure_demo_teammates(&mut tx, org_id, user_id, &teammate_password_hash).await?;

    let board_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM boards WHERE organization_id = $1")
            .bind(org_id)
            .fetch_one(&mut *tx)
            .await?;

    if board_count == 0 {
        populate_demo_org_data(&mut tx, org_id, roster).await?;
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
    let teammate_password_hash = hash_password(generate_session_token()).await?;

    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(DEMO_SEED_LOCK_KEY)
        .execute(&mut *tx)
        .await?;

    // Delete ONLY demo organization data; ON DELETE CASCADE clears columns, sprints,
    // sprint_daily_snapshots, items, feedback_entries, board_intake_tokens, and team_members.
    sqlx::query("DELETE FROM outbound_deliveries WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM outbound_channels WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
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

    sqlx::query("DELETE FROM board_categories WHERE organization_id = $1")
        .bind(demo_org_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM organization_item_types WHERE organization_id = $1 AND is_system = false",
    )
    .bind(demo_org_id)
    .execute(&mut *tx)
    .await?;
    seed_default_item_types_tx(&mut tx, demo_org_id).await?;

    let roster =
        ensure_demo_teammates(&mut tx, demo_org_id, demo_user_id, &teammate_password_hash).await?;
    populate_demo_org_data(&mut tx, demo_org_id, roster).await?;

    tx.commit().await?;
    Ok(3)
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

async fn ensure_demo_teammates(
    tx: &mut Transaction<'_, Postgres>,
    demo_org_id: Uuid,
    owner_id: Uuid,
    password_hash: &str,
) -> AppResult<DemoRoster> {
    let mut ids = Vec::with_capacity(DEMO_TEAMMATES.len());

    for &(email, display_name, role) in DEMO_TEAMMATES {
        let user_id = if let Some(id) =
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1")
                .bind(email)
                .fetch_optional(&mut **tx)
                .await?
        {
            id
        } else {
            let id = Uuid::new_v4();
            sqlx::query(
                r#"
                    INSERT INTO users (id, email, password_hash, display_name)
                    VALUES ($1, $2, $3, $4)
                    "#,
            )
            .bind(id)
            .bind(email)
            .bind(password_hash)
            .bind(display_name)
            .execute(&mut **tx)
            .await?;
            id
        };

        // Keep demo teammates strictly isolated inside Ashlar Demo Studio.
        sqlx::query(
            "DELETE FROM organization_members WHERE user_id = $1 AND organization_id <> $2",
        )
        .bind(user_id)
        .bind(demo_org_id)
        .execute(&mut **tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO organization_members (organization_id, user_id, role)
            VALUES ($1, $2, $3)
            ON CONFLICT (organization_id, user_id) DO UPDATE SET role = EXCLUDED.role
            "#,
        )
        .bind(demo_org_id)
        .bind(user_id)
        .bind(role)
        .execute(&mut **tx)
        .await?;

        ids.push(user_id);
    }

    Ok(DemoRoster {
        owner_id,
        maya_id: ids[0],
        devon_id: ids[1],
        sam_id: ids[2],
        hr_lead_id: ids[3],
    })
}

struct DemoCategories {
    gamedev_id: Uuid,
    bizdev_id: Uuid,
    hr_id: Uuid,
}

struct DemoTeams {
    gameplay_id: Uuid,
    art_id: Uuid,
    prod_id: Uuid,
    hr_id: Uuid,
}

async fn populate_demo_org_data(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    roster: DemoRoster,
) -> AppResult<()> {
    let categories = seed_demo_categories(tx, org_id).await?;
    seed_demo_custom_item_types(tx, org_id).await?;
    let teams = seed_demo_teams(tx, org_id, roster).await?;
    seed_game_dev_board(
        tx,
        org_id,
        roster,
        categories.gamedev_id,
        teams.gameplay_id,
        teams.art_id,
    )
    .await?;
    seed_biz_dev_board(tx, org_id, roster, categories.bizdev_id, teams.prod_id).await?;
    seed_hr_board(tx, org_id, roster, categories.hr_id, teams.hr_id).await?;
    Ok(())
}

async fn seed_demo_categories(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
) -> AppResult<DemoCategories> {
    let gamedev_id = Uuid::new_v4();
    let bizdev_id = Uuid::new_v4();
    let hr_id = Uuid::new_v4();

    let defs = [
        (gamedev_id, "Game Dev", "sky", 0),
        (bizdev_id, "Business Dev", "brass", 1),
        (hr_id, "Human Resources", "emerald", 2),
    ];

    for (id, name, color, pos) in defs {
        sqlx::query(
            r#"
            INSERT INTO board_categories (id, organization_id, name, color, position)
            VALUES ($1, $2, $3, $4, $5)
            "#,
        )
        .bind(id)
        .bind(org_id)
        .bind(name)
        .bind(color)
        .bind(pos)
        .execute(&mut **tx)
        .await?;
    }

    Ok(DemoCategories {
        gamedev_id,
        bizdev_id,
        hr_id,
    })
}

async fn seed_demo_custom_item_types(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
) -> AppResult<()> {
    struct CustomTypeSeed {
        slug: &'static str,
        label: &'static str,
        color: &'static str,
        icon: &'static str,
        show_deal_fields: bool,
        contact_field_label: Option<&'static str>,
        position: i32,
    }

    const HR_TYPES: &[CustomTypeSeed] = &[
        CustomTypeSeed {
            slug: "candidate",
            label: "Candidate",
            color: "emerald",
            icon: "user-plus",
            show_deal_fields: true,
            contact_field_label: Some("Candidate / Employee"),
            position: 3,
        },
        CustomTypeSeed {
            slug: "onboarding",
            label: "Onboarding",
            color: "violet",
            icon: "clipboard-check",
            show_deal_fields: false,
            contact_field_label: Some("Candidate / Employee"),
            position: 4,
        },
        CustomTypeSeed {
            slug: "policy",
            label: "Policy",
            color: "indigo",
            icon: "shield-check",
            show_deal_fields: false,
            contact_field_label: None,
            position: 5,
        },
    ];

    for t in HR_TYPES {
        sqlx::query(
            r#"
            INSERT INTO organization_item_types (
                id, organization_id, slug, label, color, icon,
                show_bug_fields, show_story_points, show_deal_fields, show_due_date,
                contact_field_label, is_system, position
            )
            VALUES ($1, $2, $3, $4, $5, $6, false, false, $7, true, $8, false, $9)
            ON CONFLICT (organization_id, slug) DO NOTHING
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(t.slug)
        .bind(t.label)
        .bind(t.color)
        .bind(t.icon)
        .bind(t.show_deal_fields)
        .bind(t.contact_field_label)
        .bind(t.position)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

async fn seed_demo_teams(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    roster: DemoRoster,
) -> AppResult<DemoTeams> {
    let gameplay_id = Uuid::new_v4();
    let art_id = Uuid::new_v4();
    let prod_id = Uuid::new_v4();
    let hr_id = Uuid::new_v4();

    struct TeamSeed<'a> {
        id: Uuid,
        name: &'a str,
        description: &'a str,
        team_type: &'a str,
        parent_team_id: Option<Uuid>,
        leader_id: Uuid,
        members: &'a [(Uuid, &'a str, bool)],
    }

    // Gameplay Engineering (Department) led by Ashlar Demo (owner), with Maya Lin as roster co-manager.
    // Art & Audio (Squad under Gameplay Engineering) led by Devon Park (org 'member').
    // Production & BizDev (Department) led by Ashlar Demo, includes Maya Lin — gates BizDev board.
    // People & HR (Department) led by Elena Vance (hr.lead@ashlar.demo, org 'member') — gates confidential HR board.
    let team_specs = [
        TeamSeed {
            id: gameplay_id,
            name: "Gameplay Engineering",
            description: "Core combat, physics, performance, and build stability",
            team_type: "Department",
            parent_team_id: None,
            leader_id: roster.owner_id,
            members: &[
                (roster.owner_id, "Studio Director", true),
                (roster.maya_id, "Tech Director", true),
                (roster.sam_id, "Gameplay QA", false),
            ],
        },
        TeamSeed {
            id: art_id,
            name: "Art & Audio",
            description: "Environment shaders, UI polish, and FMOD soundscapes",
            team_type: "Squad",
            parent_team_id: Some(gameplay_id),
            leader_id: roster.devon_id,
            members: &[
                (roster.devon_id, "Art Lead", true),
                (roster.sam_id, "QA Liaison", false),
                (roster.owner_id, "Producer", false),
            ],
        },
        TeamSeed {
            id: prod_id,
            name: "Production & BizDev",
            description: "Publisher outreach, contracts, grants, and executive studio planning",
            team_type: "Department",
            parent_team_id: None,
            leader_id: roster.owner_id,
            members: &[
                (roster.owner_id, "Executive Producer", true),
                (roster.maya_id, "Technical Producer", false),
            ],
        },
        TeamSeed {
            id: hr_id,
            name: "People & HR",
            description:
                "Recruiting, confidential offers, onboarding checklists, and studio policies",
            team_type: "Department",
            parent_team_id: None,
            leader_id: roster.hr_lead_id,
            members: &[
                (roster.hr_lead_id, "HR Lead", true),
                (roster.owner_id, "Executive Sponsor", false),
            ],
        },
    ];

    for spec in team_specs {
        sqlx::query(
            r#"
            INSERT INTO teams (id, organization_id, name, description, team_type, parent_team_id, leader_user_id)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(spec.id)
        .bind(org_id)
        .bind(spec.name)
        .bind(spec.description)
        .bind(spec.team_type)
        .bind(spec.parent_team_id)
        .bind(spec.leader_id)
        .execute(&mut **tx)
        .await?;

        for &(member_id, team_role, can_manage_roster) in spec.members {
            sqlx::query(
                r#"
                INSERT INTO team_members (team_id, organization_id, user_id, team_role, can_manage_roster)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (team_id, user_id) DO NOTHING
                "#,
            )
            .bind(spec.id)
            .bind(org_id)
            .bind(member_id)
            .bind(team_role)
            .bind(can_manage_roster)
            .execute(&mut **tx)
            .await?;
        }
    }

    Ok(DemoTeams {
        gameplay_id,
        art_id,
        prod_id,
        hr_id,
    })
}

async fn seed_game_dev_board(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    roster: DemoRoster,
    category_id: Uuid,
    gameplay_team_id: Uuid,
    art_team_id: Uuid,
) -> AppResult<()> {
    let board_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO boards (
            id, organization_id, name, description, gamification_enabled, category_id, visibility
        )
        VALUES ($1, $2, $3, $4, true, $5, 'org')
        "#,
    )
    .bind(board_id)
    .bind(org_id)
    .bind("Clockwork Orchard — Alpha")
    .bind("Core alpha gameplay loop, playtest bug triage, and sprint burndown")
    .bind(category_id)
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

    let sink = InAppDbSink::default();
    let mut col_positions = [0i32; 4];
    for (idx, item) in items.iter().enumerate() {
        let (col_id, is_done) = col_ids[item.col_idx];
        let pos = col_positions[item.col_idx];
        col_positions[item.col_idx] += 1;

        // Assign sample teams & example studio teammates:
        // Backlog items (idx 0 & 1) remain unassigned to an individual so they populate
        // the Team Triage Queue and leader notifications out of the box.
        let (assignee_team_id, assignee_user_id) = match idx {
            0 => (Some(art_team_id), None),
            1 => (Some(gameplay_team_id), None),
            2 => (Some(gameplay_team_id), Some(roster.maya_id)),
            3 => (Some(art_team_id), Some(roster.devon_id)),
            4 => (Some(gameplay_team_id), Some(roster.sam_id)),
            5 => (Some(gameplay_team_id), Some(roster.owner_id)),
            6 | 8 | 9 => (Some(gameplay_team_id), Some(roster.maya_id)),
            7 | 10 => (Some(art_team_id), Some(roster.devon_id)),
            _ => (None, if is_done { Some(roster.owner_id) } else { None }),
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
        .bind(roster.owner_id)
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
                    actor_user_id: roster.owner_id,
                    actor_display_name: DEMO_USER_DISPLAY_NAME,
                    prev_team_id: None,
                    prev_user_id: None,
                    next_team_id: assignee_team_id,
                    next_user_id: None,
                    outbound_public_base_url: None,
                },
            )
            .await?;
        }

        // Seed realistic studio collaboration comments on key in-progress/QA bugs.
        let seeded_comments: &[(Uuid, &str)] = match idx {
            2 => &[
                (
                    roster.sam_id,
                    "Confirmed on Steam Deck and integrated Iris Xe: instanced leaf emitter spikes to 48ms when wind intensity > 0.7.",
                ),
                (
                    roster.maya_id,
                    "Capping active leaf quads to 600 and switching to GPU frustum culling. Ready for QA re-check after lunch.",
                ),
            ],
            4 => &[(
                roster.devon_id,
                "Tagged greenhouse roof trusses with CameraFade layer so max zoom stays crisp without clipping.",
            )],
            _ => &[],
        };

        for &(author_id, body) in seeded_comments {
            let comment_id = Uuid::new_v4();
            let is_maya_edited = idx == 2 && author_id == roster.maya_id;
            let initial_draft = "Capping active leaf quads to 900 and profiling GPU culling first.";

            sqlx::query(
                r#"
                INSERT INTO item_comments (id, organization_id, item_id, author_id, body, edited_at)
                VALUES ($1, $2, $3, $4, $5, CASE WHEN $6 THEN now() - interval '2 hours' ELSE NULL END)
                "#,
            )
            .bind(comment_id)
            .bind(org_id)
            .bind(item_id)
            .bind(author_id)
            .bind(body)
            .bind(is_maya_edited)
            .execute(&mut **tx)
            .await?;

            ensure_item_watcher_tx(tx, org_id, item_id, author_id).await?;

            if is_maya_edited {
                record_communication_revision_tx(
                    tx,
                    RevisionInsert {
                        organization_id: org_id,
                        board_id,
                        entity_type: "item_comment",
                        entity_id: comment_id,
                        item_id: Some(item_id),
                        action: "created",
                        actor_user_id: Some(author_id),
                        previous_body: None,
                        new_body: Some(initial_draft),
                        reason: None,
                    },
                )
                .await?;
                record_communication_revision_tx(
                    tx,
                    RevisionInsert {
                        organization_id: org_id,
                        board_id,
                        entity_type: "item_comment",
                        entity_id: comment_id,
                        item_id: Some(item_id),
                        action: "edited",
                        actor_user_id: Some(author_id),
                        previous_body: Some(initial_draft),
                        new_body: Some(body),
                        reason: None,
                    },
                )
                .await?;
            } else {
                record_communication_revision_tx(
                    tx,
                    RevisionInsert {
                        organization_id: org_id,
                        board_id,
                        entity_type: "item_comment",
                        entity_id: comment_id,
                        item_id: Some(item_id),
                        action: "created",
                        actor_user_id: Some(author_id),
                        previous_body: None,
                        new_body: Some(body),
                        reason: None,
                    },
                )
                .await?;
            }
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

    // Seed a Milestone parent card (outside Sprint 4 so burndown totals remain exact at 42 pts)
    // with 3 linked subtasks showing live rollup progress (1/3 done) across teams.
    let milestone_parent_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO items (
            id, organization_id, board_id, column_id, assignee_user_id, assignee_team_id,
            item_type, title, description, priority, build_version, due_date,
            position, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, 'task', $7, $8, 'high', 'v0.4.2-alpha', $9, $10, $11)
        "#,
    )
    .bind(milestone_parent_id)
    .bind(org_id)
    .bind(board_id)
    .bind(col_ids[1].0) // In Progress
    .bind(roster.owner_id)
    .bind(gameplay_team_id)
    .bind("Milestone: Public Alpha Demo Package")
    .bind("End-to-end checklist for locking Steam Next Fest demo build, trailer capture, and QA sign-off.")
    .bind(today + Duration::days(6))
    .bind(col_positions[1])
    .bind(roster.owner_id)
    .execute(&mut **tx)
    .await?;
    col_positions[1] += 1;

    struct MilestoneSubtaskSeed<'a> {
        col_idx: usize,
        title: &'a str,
        description: &'a str,
        user_id: Option<Uuid>,
        team_id: Option<Uuid>,
        due_offset: i64,
    }

    let milestone_subtasks = [
        MilestoneSubtaskSeed {
            col_idx: 3, // Done
            title: "Lock vertical slice save-file schema migration",
            description: "Confirm clean upgrade from v0.4.1 saves without losing unlocked seeds.",
            user_id: Some(roster.maya_id),
            team_id: Some(gameplay_team_id),
            due_offset: -1,
        },
        MilestoneSubtaskSeed {
            col_idx: 2, // Playtest QA
            title: "Capture 60fps 1440p orchard combat B-roll",
            description: "Record twilight biome boss parry showcase for Steam store page.",
            user_id: Some(roster.devon_id),
            team_id: Some(art_team_id),
            due_offset: 3,
        },
        MilestoneSubtaskSeed {
            col_idx: 0, // Backlog
            title: "Run full controller smoke test on Steam Deck OLED",
            description: "Verify suspend/resume, glyph prompts, and 45fps frame pacing.",
            user_id: Some(roster.sam_id),
            team_id: Some(gameplay_team_id),
            due_offset: 5,
        },
    ];

    for sub in milestone_subtasks {
        let (sub_col_id, sub_is_done) = col_ids[sub.col_idx];
        let sub_pos = col_positions[sub.col_idx];
        col_positions[sub.col_idx] += 1;
        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, parent_item_id,
                assignee_user_id, assignee_team_id, item_type, title, description,
                priority, build_version, due_date, position, created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, 'task', $8, $9,
                'medium', 'v0.4.2-alpha', $10, $11, $12,
                CASE WHEN $13 THEN now() - interval '1 day' ELSE NULL END
            )
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(board_id)
        .bind(sub_col_id)
        .bind(milestone_parent_id)
        .bind(sub.user_id)
        .bind(sub.team_id)
        .bind(sub.title)
        .bind(sub.description)
        .bind(today + Duration::days(sub.due_offset))
        .bind(sub_pos)
        .bind(roster.owner_id)
        .bind(sub_is_done)
        .execute(&mut **tx)
        .await?;
    }

    // Seed calm Game Dev board discussion notes & threaded replies (logged in communication_revisions).
    let pinned_note_id = Uuid::new_v4();
    let pinned_note_body = "Cutting build v0.4.2-alpha Friday 16:00 UTC. Please verify Steam Deck leaf shader cap, boss arena save-exit restore, and controller glyph prompts before tagging.";
    sqlx::query(
        r#"
        INSERT INTO board_messages (
            id, organization_id, board_id, author_id, title, body, is_pinned, created_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, true, now() - interval '6 hours')
        "#,
    )
    .bind(pinned_note_id)
    .bind(org_id)
    .bind(board_id)
    .bind(roster.maya_id)
    .bind("Sprint 4 Alpha Build Cut — Checklist")
    .bind(pinned_note_body)
    .execute(&mut **tx)
    .await?;

    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "board_message",
            entity_id: pinned_note_id,
            item_id: None,
            action: "created",
            actor_user_id: Some(roster.maya_id),
            previous_body: None,
            new_body: Some(pinned_note_body),
            reason: None,
        },
    )
    .await?;

    let reply_sam_id = Uuid::new_v4();
    let reply_sam_body = "Smoke-tested save-exit on Deck OLED — ready to re-verify leaf culling as soon as the shader patch lands.";
    sqlx::query(
        r#"
        INSERT INTO board_messages (
            id, organization_id, board_id, parent_message_id, author_id, body, created_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, now() - interval '4 hours')
        "#,
    )
    .bind(reply_sam_id)
    .bind(org_id)
    .bind(board_id)
    .bind(pinned_note_id)
    .bind(roster.sam_id)
    .bind(reply_sam_body)
    .execute(&mut **tx)
    .await?;

    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "board_message",
            entity_id: reply_sam_id,
            item_id: None,
            action: "created",
            actor_user_id: Some(roster.sam_id),
            previous_body: None,
            new_body: Some(reply_sam_body),
            reason: None,
        },
    )
    .await?;

    let unpromoted_note_id = Uuid::new_v4();
    let unpromoted_note_body = "Playtesters noted orchard wind ambience peaks slightly over dialogue in Act 2. Should we promote this into an audio mix tuning card for next sprint?";
    sqlx::query(
        r#"
        INSERT INTO board_messages (
            id, organization_id, board_id, author_id, title, body, is_pinned, created_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, false, now() - interval '90 minutes')
        "#,
    )
    .bind(unpromoted_note_id)
    .bind(org_id)
    .bind(board_id)
    .bind(roster.devon_id)
    .bind("Audio Ducking & Wind Ambience Note")
    .bind(unpromoted_note_body)
    .execute(&mut **tx)
    .await?;

    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "board_message",
            entity_id: unpromoted_note_id,
            item_id: None,
            action: "created",
            actor_user_id: Some(roster.devon_id),
            previous_body: None,
            new_body: Some(unpromoted_note_body),
            reason: None,
        },
    )
    .await?;

    Ok(())
}

async fn seed_biz_dev_board(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    roster: DemoRoster,
    category_id: Uuid,
    prod_team_id: Uuid,
) -> AppResult<()> {
    let board_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO boards (
            id, organization_id, name, description, gamification_enabled,
            category_id, visibility, default_item_type
        )
        VALUES ($1, $2, $3, $4, false, $5, 'restricted', 'deal')
        "#,
    )
    .bind(board_id)
    .bind(org_id)
    .bind("Publisher & B2B Outreach")
    .bind("Indie publisher pitches, platform showcase deals, and B2B licensing pipeline")
    .bind(category_id)
    .execute(&mut **tx)
    .await?;

    // Restrict Business Dev & Executive Planning board to Production & BizDev (plus org owners/admins).
    sqlx::query(
        r#"
        INSERT INTO board_teams (board_id, organization_id, team_id)
        VALUES ($1, $2, $3)
        "#,
    )
    .bind(board_id)
    .bind(org_id)
    .bind(prod_team_id)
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
    for (idx, deal) in deals.iter().enumerate() {
        let (col_id, is_done) = col_ids[deal.col_idx];
        let pos = col_positions[deal.col_idx];
        col_positions[deal.col_idx] += 1;

        let deal_owner = if idx % 2 == 0 {
            roster.owner_id
        } else {
            roster.maya_id
        };

        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, assignee_user_id, item_type, title,
                description, priority, deal_value_cents, deal_contact,
                position, created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7,
                $8, $9, $10, $11,
                $12, $13, CASE WHEN $14 THEN now() - interval '3 days' ELSE NULL END
            )
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(board_id)
        .bind(col_id)
        .bind(deal_owner)
        .bind(deal.item_type)
        .bind(deal.title)
        .bind(deal.description)
        .bind(deal.priority)
        .bind(deal.deal_value_cents)
        .bind(deal.deal_contact)
        .bind(pos)
        .bind(roster.owner_id)
        .bind(is_done)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

async fn seed_hr_board(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    roster: DemoRoster,
    category_id: Uuid,
    hr_team_id: Uuid,
) -> AppResult<()> {
    let board_id = Uuid::new_v4();
    sqlx::query(
        r#"
        INSERT INTO boards (
            id, organization_id, name, description, gamification_enabled,
            category_id, visibility, default_item_type
        )
        VALUES ($1, $2, $3, $4, false, $5, 'restricted', 'candidate')
        "#,
    )
    .bind(board_id)
    .bind(org_id)
    .bind("HR — Hiring & Onboarding")
    .bind("Confidential candidate pipeline, new-hire onboarding checklists, and studio policies")
    .bind(category_id)
    .execute(&mut **tx)
    .await?;

    // Restrict HR board strictly to People & HR department (non-member admins cannot see it).
    sqlx::query("INSERT INTO board_teams (board_id, organization_id, team_id) VALUES ($1, $2, $3)")
        .bind(board_id)
        .bind(org_id)
        .bind(hr_team_id)
        .execute(&mut **tx)
        .await?;

    for slug in ["candidate", "onboarding", "policy", "task"] {
        sqlx::query(
            "INSERT INTO board_item_types (board_id, organization_id, item_type_slug) VALUES ($1, $2, $3)",
        )
        .bind(board_id)
        .bind(org_id)
        .bind(slug)
        .execute(&mut **tx)
        .await?;
    }

    let col_defs = [
        ("Applied", 0, false),
        ("Screening", 1, false),
        ("Interview", 2, false),
        ("Offer", 3, false),
        ("Hired", 4, true),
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

    // Per-board HR custom fields
    let role_level_opts = vec![
        "Mid".to_string(),
        "Senior".to_string(),
        "Staff".to_string(),
        "Lead".to_string(),
    ];
    let emp_type_opts = vec![
        "Full-time".to_string(),
        "Contract".to_string(),
        "Intern".to_string(),
    ];

    struct DemoCustomFieldSeed {
        key: &'static str,
        label: &'static str,
        field_type: &'static str,
        options: Vec<String>,
        required: bool,
        show_on_card: bool,
        position: i32,
    }

    let custom_field_defs = [
        DemoCustomFieldSeed {
            key: "role_level",
            label: "Role Level",
            field_type: "select",
            options: role_level_opts,
            required: false,
            show_on_card: true,
            position: 0,
        },
        DemoCustomFieldSeed {
            key: "employment_type",
            label: "Employment Type",
            field_type: "select",
            options: emp_type_opts,
            required: false,
            show_on_card: true,
            position: 1,
        },
        DemoCustomFieldSeed {
            key: "target_start_date",
            label: "Target Start Date",
            field_type: "date",
            options: Vec::new(),
            required: false,
            show_on_card: false,
            position: 2,
        },
    ];

    for def in custom_field_defs {
        sqlx::query(
            r#"
            INSERT INTO board_custom_fields (
                id, organization_id, board_id, field_key, label, field_type,
                options, required, show_on_card, position
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(board_id)
        .bind(def.key)
        .bind(def.label)
        .bind(def.field_type)
        .bind(&def.options)
        .bind(def.required)
        .bind(def.show_on_card)
        .bind(def.position)
        .execute(&mut **tx)
        .await?;
    }

    let today = Utc::now().date_naive();
    let target_start_str = (today + Duration::days(14)).format("%Y-%m-%d").to_string();
    let mut col_positions = [0i32; 5];

    struct HrCardSeed<'a> {
        col_idx: usize,
        item_type: &'a str,
        title: &'a str,
        description: &'a str,
        priority: &'a str,
        contact: Option<&'a str>,
        due_offset: i64,
        assignee_user: Option<Uuid>,
        custom_fields: serde_json::Value,
    }

    let hr_cards = [
        HrCardSeed {
            col_idx: 0,
            item_type: "candidate",
            title: "Morgan Chen — Senior Graphics Programmer",
            description:
                "Strong Vulkan & custom stylized foliage shader reel; referred by engine community.",
            priority: "high",
            contact: Some("morgan.chen@example.org"),
            due_offset: 5,
            assignee_user: Some(roster.hr_lead_id),
            custom_fields: json!({
                "role_level": "Senior",
                "employment_type": "Full-time"
            }),
        },
        HrCardSeed {
            col_idx: 1,
            item_type: "candidate",
            title: "Priya Nair — Technical Sound Designer",
            description: "FMOD adaptive weather audio portfolio; scheduling 30-min intro call.",
            priority: "medium",
            contact: Some("priya.nair@example.org"),
            due_offset: 3,
            assignee_user: Some(roster.hr_lead_id),
            custom_fields: json!({
                "role_level": "Mid",
                "employment_type": "Contract"
            }),
        },
        HrCardSeed {
            col_idx: 2,
            item_type: "candidate",
            title: "Lucas Meyer — Gameplay Systems Engineer",
            description:
                "Completed technical pairing session; panel debrief scheduled with studio leads.",
            priority: "high",
            contact: Some("lucas.meyer@example.org"),
            due_offset: 2,
            assignee_user: Some(roster.hr_lead_id),
            custom_fields: json!({
                "role_level": "Senior",
                "employment_type": "Full-time"
            }),
        },
        HrCardSeed {
            col_idx: 1,
            item_type: "policy",
            title: "2026 Remote Equipment Stipend Policy Refresh",
            description:
                "Update ergonomic desk & Steam Deck testing hardware reimbursement guidelines.",
            priority: "low",
            contact: None,
            due_offset: 10,
            assignee_user: Some(roster.owner_id),
            custom_fields: json!({}),
        },
    ];

    for card in hr_cards {
        let (col_id, is_done) = col_ids[card.col_idx];
        let pos = col_positions[card.col_idx];
        col_positions[card.col_idx] += 1;

        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, assignee_user_id, assignee_team_id,
                item_type, title, description, priority, deal_contact, due_date,
                custom_fields, position, created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15,
                CASE WHEN $16 THEN now() - interval '1 day' ELSE NULL END
            )
            "#,
        )
        .bind(Uuid::new_v4())
        .bind(org_id)
        .bind(board_id)
        .bind(col_id)
        .bind(card.assignee_user)
        .bind(hr_team_id)
        .bind(card.item_type)
        .bind(card.title)
        .bind(card.description)
        .bind(card.priority)
        .bind(card.contact)
        .bind(today + Duration::days(card.due_offset))
        .bind(&card.custom_fields)
        .bind(pos)
        .bind(roster.hr_lead_id)
        .bind(is_done)
        .execute(&mut **tx)
        .await?;
    }

    // Parent Onboarding card with 3 linked subtasks (1 Hired/Done, 1 assigned to Elena, 1 unassigned in People & HR triage)
    let onboarding_parent_id = Uuid::new_v4();
    let offer_col_id = col_ids[3].0;
    let offer_pos = col_positions[3];
    col_positions[3] += 1;

    sqlx::query(
        r#"
        INSERT INTO items (
            id, organization_id, board_id, column_id, assignee_user_id, assignee_team_id,
            item_type, title, description, priority, deal_contact, due_date,
            custom_fields, position, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, 'onboarding', $7, $8, 'high', $9, $10, $11, $12, $13)
        "#,
    )
    .bind(onboarding_parent_id)
    .bind(org_id)
    .bind(board_id)
    .bind(offer_col_id)
    .bind(roster.hr_lead_id)
    .bind(hr_team_id)
    .bind("Onboard Alex Kim — Senior Environment Artist")
    .bind(
        "Coordinate signed offer packet, workstation provisioning, and week-1 studio orientation.",
    )
    .bind("alex.kim@example.org")
    .bind(today + Duration::days(14))
    .bind(json!({
        "role_level": "Senior",
        "employment_type": "Full-time",
        "target_start_date": target_start_str
    }))
    .bind(offer_pos)
    .bind(roster.hr_lead_id)
    .execute(&mut **tx)
    .await?;

    struct HrSubtaskSeed<'a> {
        col_idx: usize,
        item_type: &'a str,
        title: &'a str,
        description: &'a str,
        user_id: Option<Uuid>,
        due_offset: i64,
    }

    let sink = InAppDbSink::default();
    let hr_subtasks = [
        HrSubtaskSeed {
            col_idx: 4, // Hired (Done)
            item_type: "task",
            title: "Verify countersigned offer letter & studio NDA",
            description: "Archive signed PDF in confidential HR folder.",
            user_id: Some(roster.hr_lead_id),
            due_offset: -1,
        },
        HrSubtaskSeed {
            col_idx: 3, // Offer
            item_type: "onboarding",
            title: "Provision workstation & engine repo credentials",
            description: "Coordinate laptop shipping and SSH/Git access prior to start date.",
            user_id: None, // Unassigned in People & HR team -> shows up in HR Team Triage!
            due_offset: 7,
        },
        HrSubtaskSeed {
            col_idx: 2, // Interview/prep
            item_type: "onboarding",
            title: "Schedule week-1 studio orientation & art buddy intro",
            description: "Book calendar sessions with Elena and Devon for day-1 welcome.",
            user_id: Some(roster.hr_lead_id),
            due_offset: 10,
        },
    ];

    for sub in hr_subtasks {
        let (sub_col_id, sub_is_done) = col_ids[sub.col_idx];
        let sub_pos = col_positions[sub.col_idx];
        col_positions[sub.col_idx] += 1;
        let sub_id = Uuid::new_v4();

        sqlx::query(
            r#"
            INSERT INTO items (
                id, organization_id, board_id, column_id, parent_item_id,
                assignee_user_id, assignee_team_id, item_type, title, description,
                priority, due_date, position, created_by, completed_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                'medium', $11, $12, $13,
                CASE WHEN $14 THEN now() - interval '1 day' ELSE NULL END
            )
            "#,
        )
        .bind(sub_id)
        .bind(org_id)
        .bind(board_id)
        .bind(sub_col_id)
        .bind(onboarding_parent_id)
        .bind(sub.user_id)
        .bind(hr_team_id)
        .bind(sub.item_type)
        .bind(sub.title)
        .bind(sub.description)
        .bind(today + Duration::days(sub.due_offset))
        .bind(sub_pos)
        .bind(roster.hr_lead_id)
        .bind(sub_is_done)
        .execute(&mut **tx)
        .await?;

        if sub.user_id.is_none() {
            handle_assignment_transition_tx(
                tx,
                &sink,
                AssignmentTransition {
                    organization_id: org_id,
                    board_id,
                    item_id: sub_id,
                    item_title: sub.title,
                    actor_user_id: roster.hr_lead_id,
                    actor_display_name: "Elena Vance (HR Lead)",
                    prev_team_id: None,
                    prev_user_id: None,
                    next_team_id: Some(hr_team_id),
                    next_user_id: None,
                    outbound_public_base_url: None,
                },
            )
            .await?;
        }
    }

    // Seed a confidential HR comment with an edited revision trail + pinned HR board note.
    let hr_comment_id = Uuid::new_v4();
    let hr_draft = "Offer packet sent; waiting on workstation specs from IT.";
    let hr_final =
        "Countersigned offer packet archived; workstation specs confirmed and shipping Monday.";
    sqlx::query(
        r#"
        INSERT INTO item_comments (id, organization_id, item_id, author_id, body, edited_at)
        VALUES ($1, $2, $3, $4, $5, now() - interval '1 hour')
        "#,
    )
    .bind(hr_comment_id)
    .bind(org_id)
    .bind(onboarding_parent_id)
    .bind(roster.hr_lead_id)
    .bind(hr_final)
    .execute(&mut **tx)
    .await?;

    ensure_item_watcher_tx(tx, org_id, onboarding_parent_id, roster.hr_lead_id).await?;
    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "item_comment",
            entity_id: hr_comment_id,
            item_id: Some(onboarding_parent_id),
            action: "created",
            actor_user_id: Some(roster.hr_lead_id),
            previous_body: None,
            new_body: Some(hr_draft),
            reason: None,
        },
    )
    .await?;
    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "item_comment",
            entity_id: hr_comment_id,
            item_id: Some(onboarding_parent_id),
            action: "edited",
            actor_user_id: Some(roster.hr_lead_id),
            previous_body: Some(hr_draft),
            new_body: Some(hr_final),
            reason: None,
        },
    )
    .await?;

    let hr_note_id = Uuid::new_v4();
    let hr_note_body = "Reminder: keep all compensation bands, signed offer packets, and candidate notes strictly on this restricted board. Communication revisions are logged immutably for HR compliance.";
    sqlx::query(
        r#"
        INSERT INTO board_messages (
            id, organization_id, board_id, author_id, title, body, is_pinned, created_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, true, now() - interval '5 hours')
        "#,
    )
    .bind(hr_note_id)
    .bind(org_id)
    .bind(board_id)
    .bind(roster.hr_lead_id)
    .bind("Confidential HR Handling & Audit Policy")
    .bind(hr_note_body)
    .execute(&mut **tx)
    .await?;

    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "board_message",
            entity_id: hr_note_id,
            item_id: None,
            action: "created",
            actor_user_id: Some(roster.hr_lead_id),
            previous_body: None,
            new_body: Some(hr_note_body),
            reason: None,
        },
    )
    .await?;

    let hr_reply_id = Uuid::new_v4();
    let hr_reply_body = "Confirmed — non-HR admins cannot view this board or its audit timeline.";
    sqlx::query(
        r#"
        INSERT INTO board_messages (
            id, organization_id, board_id, parent_message_id, author_id, body, created_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, now() - interval '3 hours')
        "#,
    )
    .bind(hr_reply_id)
    .bind(org_id)
    .bind(board_id)
    .bind(hr_note_id)
    .bind(roster.owner_id)
    .bind(hr_reply_body)
    .execute(&mut **tx)
    .await?;

    record_communication_revision_tx(
        tx,
        RevisionInsert {
            organization_id: org_id,
            board_id,
            entity_type: "board_message",
            entity_id: hr_reply_id,
            item_id: None,
            action: "created",
            actor_user_id: Some(roster.owner_id),
            previous_body: None,
            new_body: Some(hr_reply_body),
            reason: None,
        },
    )
    .await?;

    Ok(())
}
