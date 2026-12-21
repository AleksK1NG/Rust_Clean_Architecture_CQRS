mod billing_operation;
mod cancellation;
mod order;
mod order_item;
mod order_status;
mod values;

use super::{Order, OrderItem};
use crate::test_constants::{CONFIRM_ORDER_ERROR, CREATE_ORDER_ERROR, ITEM_NAME, ITEM_SKU, REQUEST_PAYMENT_ERROR};
use uuid::Uuid;

fn terms() -> super::CheckoutTerms {
    super::CheckoutTerms {
        sales_channel: super::SalesChannel::Web,
        fulfillment_method: super::FulfillmentMethod::Pickup,
        tax_rate_bps: 0.try_into().unwrap(),
        shipping: 0.try_into().unwrap(),
    }
}

fn item() -> OrderItem {
    OrderItem {
        id: Uuid::now_v7().into(),
        subtotal: 319_800.try_into().unwrap(),
        discount: 0.try_into().unwrap(),
        tax: 0.try_into().unwrap(),
        total: 319_800.try_into().unwrap(),
        product_id: Uuid::now_v7().into(),
        sku: ITEM_SKU.to_owned().try_into().unwrap(),
        description: "Test laptop".into(),
        brand: "Apple".into(),
        model: "Pro".into(),
        category: "Laptops".into(),
        image_urls: vec!["https://example.test/laptop.svg".into()],
        attributes: Default::default(),
        list_price: 159_900.try_into().unwrap(),
        title: ITEM_NAME.to_owned(),
        unit_price: 159_900.try_into().unwrap(),
        quantity: 2.try_into().unwrap(),
    }
}

fn created_order() -> Order {
    Order::create(Uuid::now_v7().into(), vec![item()], terms()).expect(CREATE_ORDER_ERROR)
}

fn pending_payment() -> Order {
    let mut order = created_order();

    order.confirm().expect(CONFIRM_ORDER_ERROR);

    order.request_payment().expect(REQUEST_PAYMENT_ERROR);

    order
}
