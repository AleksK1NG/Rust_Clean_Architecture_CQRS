use super::item;
use crate::orders::domain::{CatalogProduct, Order, OrderError, OrderItem};
use crate::test_constants::{ITEM_NAME, ITEM_SKU, OTHER_CURRENCY, USD_CURRENCY};
use uuid::Uuid;

#[test]
fn line_and_order_totals_reject_overflow() {
    let mut expensive_item = item();
    expensive_item.unit_price = i64::MAX.try_into().unwrap();
    expensive_item.list_price = i64::MAX.try_into().unwrap();

    assert_eq!(expensive_item.validate(super::terms().tax_rate_bps), Err(OrderError::TotalOverflow));

    expensive_item.quantity = 1.try_into().unwrap();
    expensive_item.subtotal = i64::MAX.try_into().unwrap();
    expensive_item.total = i64::MAX.try_into().unwrap();

    let order_creation_result = Order::create(Uuid::now_v7().into(), vec![expensive_item, item()], super::terms());

    assert!(matches!(order_creation_result, Err(OrderError::TotalOverflow)));
}

#[test]
fn unavailable_or_invalid_offers_cannot_be_ordered() {
    let catalog_product = CatalogProduct {
        id: Uuid::now_v7().into(),
        sku: ITEM_SKU.to_owned().try_into().unwrap(),
        description: "Test laptop".into(),
        brand: "Apple".into(),
        model: "Pro".into(),
        category: "Laptops".into(),
        image_urls: vec!["https://example.test/laptop.svg".into()],
        attributes: Default::default(),
        list_price: 159_900.try_into().unwrap(),
        title: ITEM_NAME.to_owned(),
        currency: USD_CURRENCY.to_owned().try_into().unwrap(),
        unit_price: 100.try_into().unwrap(),
        available: true,
    };

    for invalid_offer in [
        CatalogProduct {
            available: false,
            ..catalog_product.clone()
        },
        CatalogProduct {
            currency: OTHER_CURRENCY.to_owned().try_into().unwrap(),
            ..catalog_product.clone()
        },
        CatalogProduct {
            unit_price: 159_901.try_into().unwrap(),
            ..catalog_product
        },
    ] {
        let item_creation_result = OrderItem::from_catalog_product(invalid_offer, 1.try_into().unwrap(), 800.try_into().unwrap());

        assert!(matches!(item_creation_result, Err(OrderError::ProductUnavailable)));
    }
}

#[test]
fn tax_rounds_half_up_per_line_before_shipping() {
    let offer = CatalogProduct {
        id: Uuid::now_v7().into(),
        sku: ITEM_SKU.to_owned().try_into().unwrap(),
        description: "Test laptop".into(),
        brand: "Apple".into(),
        model: "Pro".into(),
        category: "Laptops".into(),
        image_urls: vec!["https://example.test/laptop.svg".into()],
        attributes: Default::default(),
        list_price: 159_900.try_into().unwrap(),
        title: ITEM_NAME.into(),
        unit_price: 25.try_into().unwrap(),
        currency: USD_CURRENCY.to_owned().try_into().unwrap(),
        available: true,
    };

    let line = OrderItem::from_catalog_product(offer, 1.try_into().unwrap(), 200.try_into().unwrap()).unwrap();
    let order = Order::create(
        Uuid::now_v7().into(),
        vec![line],
        super::super::CheckoutTerms {
            fulfillment_method: super::super::FulfillmentMethod::Courier,
            shipping: 1500.try_into().unwrap(),
            tax_rate_bps: 200.try_into().unwrap(),
            ..super::terms()
        },
    )
    .unwrap();

    assert_eq!(order.items()[0].tax.cents(), 1);
    assert_eq!(order.items()[0].discount.cents(), 159_875);
    assert_eq!(order.total().cents(), 1526);
}

#[test]
fn product_snapshot_requires_a_title_description_and_bounded_gallery() {
    let mut line = item();
    line.title.clear();

    assert_eq!(line.validate(super::terms().tax_rate_bps), Err(OrderError::InvalidSnapshot));

    let mut line_without_description = item();
    line_without_description.description.clear();

    assert_eq!(line_without_description.validate(super::terms().tax_rate_bps), Err(OrderError::InvalidSnapshot));

    let mut line_without_images = item();
    line_without_images.image_urls.clear();

    assert_eq!(line_without_images.validate(super::terms().tax_rate_bps), Err(OrderError::InvalidSnapshot));

    let mut oversized_line = item();
    oversized_line.description = "a".repeat(16 * 1024);

    assert_eq!(oversized_line.validate(super::terms().tax_rate_bps), Err(OrderError::InvalidSnapshot));
}
