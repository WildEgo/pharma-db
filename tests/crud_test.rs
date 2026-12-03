use std::collections::HashMap;

use pharma_db::{
    database,
    models::{
        compound::{CompoundCreateRequest, CompoundQueryParams, CompoundUpdateRequest},
        formulation::{FormulationCreateRequest, FormulationUpdateRequest},
    },
    services::{MutationError, compounds, formulations},
};

fn new_compound(slug: &str) -> CompoundCreateRequest {
    CompoundCreateRequest {
        slug: slug.to_string(),
        category_id: 1,
        name: "Testosterone Cypionate".to_string(),
        locales: Some(HashMap::from([(
            "pt".to_string(),
            "Cipionato de Testosterona".to_string(),
        )])),
        aliases: Some(vec!["Test C".to_string(), "Depo-Testosterone".to_string()]),
    }
}

fn empty_compound_query() -> CompoundQueryParams {
    CompoundQueryParams {
        search: None,
        category: None,
        page: None,
        limit: None,
        sort: None,
        order: None,
    }
}

#[tokio::test]
async fn compound_and_formulation_crud() {
    let db = database::connect_with_url("sqlite::memory:").await.unwrap();

    let created = compounds::create(&db, "en", new_compound("testosterone-cypionate"))
        .await
        .unwrap();
    assert_eq!(created.slug, "testosterone-cypionate");
    assert_eq!(created.name, "Testosterone Cypionate");
    assert_eq!(created.aliases, vec!["Test C", "Depo-Testosterone"]);

    // The alias index is rebuilt on write, so the new compound is searchable.
    let mut query = empty_compound_query();
    query.search = Some("Depo".to_string());
    let found = compounds::list(&db, "en", query).await.unwrap();
    assert!(found.data.iter().any(|c| c.id == created.id));

    // Localized names are stored and resolved by Accept-Language.
    let pt = compounds::get_by_id(&db, "pt", "testosterone-cypionate")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pt.name, "Cipionato de Testosterona");

    let updated = compounds::update(
        &db,
        "en",
        "testosterone-cypionate",
        CompoundUpdateRequest {
            slug: None,
            category_id: Some(2),
            name: Some("Test Cypionate".to_string()),
            locales: Some(HashMap::from([("es".to_string(), "Cipionato".to_string())])),
            aliases: Some(vec!["Test C".to_string()]),
        },
    )
    .await
    .unwrap();
    assert_eq!(updated.name, "Test Cypionate");
    assert_eq!(updated.category, "Peptides");
    assert_eq!(updated.aliases, vec!["Test C"]);

    let formulation = formulations::create(
        &db,
        "en",
        FormulationCreateRequest {
            compound_id: updated.id,
            name: Some("Cypionate".to_string()),
            half_life_days: Some(8.0),
            cmax: Some(10.5),
            tmax: Some(1.5),
            bioavailability: Some(0.8),
            model_name: Some("Advanced".to_string()),
            model_version: None,
            multiplier_used: None,
            data_quality: Some("estimated".to_string()),
            notes: Some("initial".to_string()),
            locales: Some(HashMap::from([("pt".to_string(), "Cipionato".to_string())])),
        },
    )
    .await
    .unwrap();
    assert_eq!(formulation.formulation.name.as_deref(), Some("Cypionate"));
    assert_eq!(formulation.formulation.half_life.value, Some(8.0));
    assert_eq!(formulation.data_quality, "estimated");

    // `Some(Some(..))` sets, `Some(None)` clears, `None` keeps.
    let formulation = formulations::update(
        &db,
        "en",
        formulation.id,
        FormulationUpdateRequest {
            compound_id: None,
            name: None,
            half_life_days: Some(Some(9.5)),
            cmax: Some(None),
            tmax: None,
            bioavailability: None,
            model_name: None,
            model_version: None,
            multiplier_used: None,
            data_quality: Some("verified".to_string()),
            notes: Some(None),
            locales: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(formulation.formulation.half_life.value, Some(9.5));
    assert_eq!(formulation.formulation.cmax.value, None);
    assert_eq!(formulation.data_quality, "verified");

    formulations::delete(&db, formulation.id).await.unwrap();
    assert!(matches!(
        formulations::delete(&db, formulation.id).await,
        Err(MutationError::NotFound(_))
    ));
    assert!(
        formulations::get_by_id(&db, "en", formulation.id, false)
            .await
            .unwrap()
            .is_none()
    );

    // Deleting the compound, by slug, cascades to its formulations.
    compounds::delete(&db, "testosterone-cypionate")
        .await
        .unwrap();
    assert!(
        compounds::get_by_id(&db, "en", &updated.id.to_string())
            .await
            .unwrap()
            .is_none()
    );
    let mut query = empty_compound_query();
    query.search = Some("Depo".to_string());
    let found = compounds::list(&db, "en", query).await.unwrap();
    assert!(found.data.is_empty());
}

#[tokio::test]
async fn mutations_validate_payloads() {
    let db = database::connect_with_url("sqlite::memory:").await.unwrap();

    compounds::create(&db, "en", new_compound("duplicate-slug"))
        .await
        .unwrap();
    assert!(matches!(
        compounds::create(&db, "en", new_compound("duplicate-slug")).await,
        Err(MutationError::Conflict(_))
    ));

    let unknown_category = CompoundCreateRequest {
        category_id: 999,
        ..new_compound("unknown-category")
    };
    assert!(matches!(
        compounds::create(&db, "en", unknown_category).await,
        Err(MutationError::Invalid(_))
    ));

    let bad_slug = CompoundCreateRequest {
        slug: "Not A Slug".to_string(),
        ..new_compound("bad-slug")
    };
    assert!(matches!(
        compounds::create(&db, "en", bad_slug).await,
        Err(MutationError::Invalid(_))
    ));

    let bad_bioavailability = formulations::create(
        &db,
        "en",
        FormulationCreateRequest {
            compound_id: 1,
            name: None,
            half_life_days: Some(7.0),
            cmax: None,
            tmax: None,
            bioavailability: Some(1.5),
            model_name: None,
            model_version: None,
            multiplier_used: None,
            data_quality: None,
            notes: None,
            locales: None,
        },
    )
    .await;
    assert!(matches!(
        bad_bioavailability,
        Err(MutationError::Invalid(_))
    ));

    let unknown_compound = formulations::create(
        &db,
        "en",
        FormulationCreateRequest {
            compound_id: 999,
            name: None,
            half_life_days: None,
            cmax: None,
            tmax: None,
            bioavailability: None,
            model_name: None,
            model_version: None,
            multiplier_used: None,
            data_quality: None,
            notes: None,
            locales: None,
        },
    )
    .await;
    assert!(matches!(unknown_compound, Err(MutationError::Invalid(_))));
}
