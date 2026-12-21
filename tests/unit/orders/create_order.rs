use crate::orders::domain::{DeliveryDetails, FulfillmentMethod, Recipient, SalesChannel};
use crate::orders::usecase::{CreateOrderCommand, RequestedProduct};
use crate::test_constants::NORMALIZE_ERROR;
use uuid::Uuid;

#[test]
fn canonical_request_is_independent_of_product_order() {
    let mut create_order_command = CreateOrderCommand {
        sales_channel: SalesChannel::Web,
        fulfillment_method: FulfillmentMethod::Pickup,
        delivery: DeliveryDetails {
            recipient: Recipient {
                first_name: "Alex".into(),
                last_name: "Example".into(),
                phone: "555-0101".into(),
                email: "alex@example.test".to_owned().try_into().unwrap(),
            },
            delivery_address: None,
        },
        customer_id: Uuid::now_v7().into(),
        items: vec![
            RequestedProduct {
                product_id: Uuid::from_u128(2).into(),
                quantity: 1.try_into().unwrap(),
            },
            RequestedProduct {
                product_id: Uuid::from_u128(1).into(),
                quantity: 2.try_into().unwrap(),
            },
        ],
    };
    let mut reversed_command = create_order_command.clone();
    reversed_command.items.reverse();

    create_order_command.validate_and_normalize(2, 2).expect(NORMALIZE_ERROR);
    reversed_command.validate_and_normalize(2, 2).expect(NORMALIZE_ERROR);

    assert_eq!(create_order_command, reversed_command);
}

#[test]
fn duplicate_products_are_rejected() {
    let requested_product = RequestedProduct {
        product_id: Uuid::now_v7().into(),
        quantity: 1.try_into().unwrap(),
    };
    let mut create_order_command = CreateOrderCommand {
        sales_channel: SalesChannel::Web,
        fulfillment_method: FulfillmentMethod::Pickup,
        delivery: DeliveryDetails {
            recipient: Recipient {
                first_name: "Alex".into(),
                last_name: "Example".into(),
                phone: "555-0101".into(),
                email: "alex@example.test".to_owned().try_into().unwrap(),
            },
            delivery_address: None,
        },
        customer_id: Uuid::now_v7().into(),
        items: vec![requested_product.clone(), requested_product],
    };

    let validation_result = create_order_command.validate_and_normalize(2, 2);

    assert!(validation_result.is_err());
}

#[test]
fn courier_requires_address_and_private_fields_stay_out_of_events() {
    let mut command = CreateOrderCommand {
        sales_channel: SalesChannel::Mobile,
        fulfillment_method: FulfillmentMethod::Courier,
        delivery: DeliveryDetails {
            recipient: Recipient {
                first_name: "Avery".into(),
                last_name: "Example".into(),
                email: "avery@example.test".to_owned().try_into().unwrap(),
                phone: "555-0142".into(),
            },
            delivery_address: None,
        },
        customer_id: Uuid::now_v7().into(),
        items: vec![RequestedProduct {
            product_id: Uuid::now_v7().into(),
            quantity: 1.try_into().unwrap(),
        }],
    };

    assert!(command.validate_and_normalize(50, 100).is_err());

    command.delivery.delivery_address = Some(crate::orders::domain::DeliveryAddress {
        country_code: "US".to_owned().try_into().unwrap(),
        state: "CA".into(),
        city: "San Francisco".into(),
        postal_code: "94105".into(),
        address_line_1: "42 Example Lane".into(),
        address_line_2: None,
        delivery_instructions: None,
    });

    command.validate_and_normalize(50, 100).unwrap();

    let mut offers: Vec<super::CatalogProduct> = serde_json::from_str(include_str!("../../../deploy/mocks/products.json")).unwrap();
    let mut offer = offers.remove(0);
    offer.id = command.items[0].product_id;

    let order = command
        .build_order(
            vec![offer],
            super::CheckoutTerms {
                sales_channel: command.sales_channel,
                fulfillment_method: command.fulfillment_method,
                tax_rate_bps: 800.try_into().unwrap(),
                shipping: 1500.try_into().unwrap(),
            },
        )
        .unwrap();

    let event = super::OrderOutboxEvent::created(&order).unwrap();
    let projection = serde_json::to_value(crate::orders::domain::OrderSearchProjection::from(order)).unwrap();

    assert_eq!(event.payload, projection);

    for private_field in ["recipient", "delivery_address", "avery@example.test", "42 Example Lane"] {
        assert!(!event.payload.to_string().contains(private_field));
    }
}
