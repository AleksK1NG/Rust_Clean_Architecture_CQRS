use super::{CatalogOfferDto, OrdersError, validate_catalog_products};
use crate::test_constants::{CATALOG_SERVICE, PRODUCT_NAME, PRODUCT_SKU, USD_CURRENCY};

#[test]
fn catalog_rejects_conflicting_prices_for_one_product() {
    let product = CatalogOfferDto {
        id: uuid::Uuid::now_v7().into(),
        sku: PRODUCT_SKU.into(),
        description: "Test laptop".into(),
        brand: "Apple".into(),
        model: "Pro".into(),
        category: "Laptops".into(),
        image_urls: vec!["https://example.test/laptop.svg".into()],
        attributes: Default::default(),
        list_price: 159_900,
        title: PRODUCT_NAME.into(),
        unit_price: 159_900,
        currency: USD_CURRENCY.into(),
        available: true,
    };
    let other_offer = CatalogOfferDto {
        unit_price: 1,
        ..product.clone()
    };

    let validation = validate_catalog_products(&[product, other_offer]);

    assert!(matches!(validation, Err(OrdersError::Dependency { service: CATALOG_SERVICE, .. })));
}

#[test]
fn negative_catalog_price_cannot_become_a_domain_offer() {
    let mut offers: Vec<CatalogOfferDto> = serde_json::from_str(include_str!("../../../deploy/mocks/products.json")).unwrap();
    let mut offer = offers.remove(0);
    offer.unit_price = -1;

    let conversion = super::CatalogProduct::try_from(offer);

    assert!(matches!(conversion, Err(super::OrderError::InvalidSnapshot)));
}
