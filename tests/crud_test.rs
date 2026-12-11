use pharma_db::{
    database,
    models::{
        KeyedTranslation, LocalizedText, TranslationMode,
        compound::{CompoundCreateRequest, CompoundQueryParams, CompoundUpdateRequest},
        formulation::{FormulationCreateRequest, FormulationQueryParams, FormulationUpdateRequest},
    },
    services::{MutationError, compounds, formulations},
};

fn plain(text: &str) -> LocalizedText {
    LocalizedText::Plain(text.to_string())
}

fn keyed(key: &str, translation: &str) -> LocalizedText {
    LocalizedText::Keyed(KeyedTranslation {
        i18n_key: key.to_string(),
        translation: translation.to_string(),
    })
}

fn many(items: &[(&str, &str)]) -> LocalizedText {
    LocalizedText::Many(
        items
            .iter()
            .map(|(key, translation)| KeyedTranslation {
                i18n_key: key.to_string(),
                translation: translation.to_string(),
            })
            .collect(),
    )
}

fn new_compound(slug: &str) -> CompoundCreateRequest {
    CompoundCreateRequest {
        slug: slug.to_string(),
        category_id: 1,
        name: many(&[
            ("en", "Testosterone Cypionate"),
            ("pt", "Cipionato de Testosterona"),
        ]),
        aliases: Some(vec!["Test C".to_string(), "Depo-Testosterone".to_string()]),
        display_unit: None,
        display_unit_ratio: None,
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
        translations: None,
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

    // `?translations=all` embeds every stored locale for sync scripts.
    let mut query = empty_compound_query();
    query.search = Some("Testosterone Cypionate".to_string());
    query.translations = Some(TranslationMode::All);
    let listed = compounds::list(&db, "en", query).await.unwrap();
    let item = listed
        .data
        .iter()
        .find(|compound| compound.id == created.id)
        .unwrap();
    assert_eq!(
        item.translations
            .as_ref()
            .unwrap()
            .get("pt")
            .map(String::as_str),
        Some("Cipionato de Testosterona")
    );

    let updated = compounds::update(
        &db,
        "en",
        "testosterone-cypionate",
        CompoundUpdateRequest {
            slug: None,
            category_id: Some(2),
            name: Some(plain("Test Cypionate")),
            aliases: Some(vec!["Test C".to_string()]),
            display_unit: None,
            display_unit_ratio: None,
            clear_display_unit: None,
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
            name: Some(plain("Cypionate")),
            half_life_days: Some(8.0),
            cmax: Some(10.5),
            tmax: Some(1.5),
            bioavailability: Some(0.8),
            model_name: Some("Advanced".to_string()),
            model_version: None,
            multiplier_used: None,
            data_quality: Some("estimated".to_string()),
            notes: Some("initial".to_string()),
        },
    )
    .await
    .unwrap();
    assert_eq!(formulation.formulation.name.as_deref(), Some("Cypionate"));
    assert_eq!(formulation.formulation.half_life.value, Some(8.0));

    let listed = formulations::list(
        &db,
        "en",
        FormulationQueryParams {
            search: None,
            compound_id: Some(updated.id),
            category: None,
            model: None,
            half_life_gte: None,
            half_life_lte: None,
            bioavailability_gte: None,
            bioavailability_lte: None,
            include_sources: None,
            page: None,
            limit: None,
            sort: None,
            order: None,
            translations: Some(TranslationMode::All),
        },
    )
    .await
    .unwrap();
    let item = listed
        .data
        .iter()
        .find(|response| response.id == formulation.id)
        .unwrap();
    assert_eq!(
        item.translations
            .as_ref()
            .unwrap()
            .get("en")
            .map(String::as_str),
        Some("Cypionate")
    );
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
        },
    )
    .await
    .unwrap();
    assert_eq!(formulation.formulation.half_life.value, Some(9.5));
    assert_eq!(formulation.formulation.cmax.value, None);
    assert_eq!(formulation.data_quality, "verified");

    // A keyed name adds that translation only.
    let localized = formulations::update(
        &db,
        "en",
        formulation.id,
        FormulationUpdateRequest {
            compound_id: None,
            name: Some(keyed("pt", "Cipionato")),
            half_life_days: None,
            cmax: None,
            tmax: None,
            bioavailability: None,
            model_name: None,
            model_version: None,
            multiplier_used: None,
            data_quality: None,
            notes: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(localized.formulation.name.as_deref(), Some("Cypionate"));
    let pt = formulations::get_by_id(&db, "pt", formulation.id, false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pt.formulation.name.as_deref(), Some("Cipionato"));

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
async fn display_unit_round_trip() {
    let db = database::connect_with_url("sqlite::memory:").await.unwrap();

    let created = compounds::create(
        &db,
        "en",
        CompoundCreateRequest {
            display_unit: Some("IU".to_string()),
            display_unit_ratio: Some(3.0),
            ..new_compound("hgh-test")
        },
    )
    .await
    .unwrap();
    assert_eq!(created.display_unit.as_deref(), Some("IU"));
    assert_eq!(created.display_unit_ratio, Some(3.0));

    let cleared = compounds::update(
        &db,
        "en",
        "hgh-test",
        CompoundUpdateRequest {
            slug: None,
            category_id: None,
            name: None,
            aliases: None,
            display_unit: None,
            display_unit_ratio: None,
            clear_display_unit: Some(true),
        },
    )
    .await
    .unwrap();
    assert!(cleared.display_unit.is_none());
    assert!(cleared.display_unit_ratio.is_none());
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
        },
    )
    .await;
    assert!(matches!(unknown_compound, Err(MutationError::Invalid(_))));
}
