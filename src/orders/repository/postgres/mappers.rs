use super::queries::{
    AMOUNT_COLUMN, CREATED_AT_COLUMN, CURRENCY_COLUMN, CUSTOMER_ID_COLUMN, ID_COLUMN, ITEMS_COLUMN, KIND_COLUMN, ORDER_ID_COLUMN, ORDER_VERSION_COLUMN,
    PAYMENT_ID_COLUMN, STATUS_COLUMN, TOTAL_COLUMN, UPDATED_AT_COLUMN, VERSION_COLUMN,
};
use crate::orders::domain::{BillingOperation, BillingSnapshot, Order, OrderSnapshot};
use crate::orders::usecase::OrdersError;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio_postgres::Row;
use uuid::Uuid;

impl TryFrom<&Row> for Order {
    type Error = anyhow::Error;

    fn try_from(order_row: &Row) -> Result<Self, Self::Error> {
        let order_snapshot = OrderSnapshot {
            checkout: serde_json::from_value(order_row.try_get("checkout")?)?,
            milestones: serde_json::from_value(order_row.try_get("milestones")?)?,
            id: order_row.try_get::<_, Uuid>(ID_COLUMN)?.into(),
            customer_id: order_row.try_get::<_, Uuid>(CUSTOMER_ID_COLUMN)?.into(),
            status: decode_name(order_row, STATUS_COLUMN)?,
            version: order_row.try_get::<_, i64>(VERSION_COLUMN)?.try_into()?,
            items: serde_json::from_value(order_row.try_get(ITEMS_COLUMN)?)?,
            total: order_row.try_get::<_, i64>(TOTAL_COLUMN)?.try_into()?,
            currency: order_row.try_get::<_, String>(CURRENCY_COLUMN)?.try_into()?,
            created_at: order_row.try_get(CREATED_AT_COLUMN)?,
            updated_at: order_row.try_get(UPDATED_AT_COLUMN)?,
        };

        Self::try_from(order_snapshot).map_err(Into::into)
    }
}

impl TryFrom<&Row> for BillingOperation {
    type Error = anyhow::Error;

    fn try_from(billing_row: &Row) -> Result<Self, Self::Error> {
        let billing_snapshot = BillingSnapshot {
            id: billing_row.try_get::<_, Uuid>(ID_COLUMN)?.into(),
            order_id: billing_row.try_get::<_, Uuid>(ORDER_ID_COLUMN)?.into(),
            order_version: billing_row.try_get::<_, Option<i64>>(ORDER_VERSION_COLUMN)?.map(TryInto::try_into).transpose()?,
            kind: decode_name(billing_row, KIND_COLUMN)?,
            status: decode_name(billing_row, STATUS_COLUMN)?,
            payment_id: billing_row.try_get::<_, Option<Uuid>>(PAYMENT_ID_COLUMN)?.map(Into::into),
            amount: billing_row.try_get::<_, i64>(AMOUNT_COLUMN)?.try_into()?,
            currency: billing_row.try_get::<_, String>(CURRENCY_COLUMN)?.try_into()?,
        };

        Self::try_from(billing_snapshot).map_err(Into::into)
    }
}

/// Converts the enumeration name from SQL to the domain type.
fn decode_name<T: DeserializeOwned>(database_row: &Row, column_name: &str) -> anyhow::Result<T> {
    Ok(serde_json::from_value(Value::String(database_row.try_get(column_name)?))?)
}

impl From<tokio_postgres::Error> for OrdersError {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::internal(error)
    }
}
