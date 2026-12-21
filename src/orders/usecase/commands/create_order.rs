use super::constants::{INVALID_CUSTOMER_OR_ITEM_COUNT, INVALID_ORDER_QUANTITY_OR_DUPLICATE_PRODUCT};
use crate::orders::constants::INVALID_RECIPIENT_OR_ADDRESS;
use crate::orders::domain::{
    CheckoutTerms, CustomerId, DeliveryDetails, FulfillmentMethod, Money, Order, OrderError, OrderItem, ProductId, Quantity, SalesChannel, TaxRate,
};
use crate::orders::ports::{CatalogClient, CatalogProduct, OrdersRepository};
use crate::orders::usecase::OrdersError;
use crate::orders::usecase::events::OrderOutboxEvent;
use crate::outbox::repository_traits::OutboxRepository;
use pg_pool::{DbPool, transaction_context};
use std::collections::HashMap;
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Arc;

/// A catalog product and the quantity requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestedProduct {
    /// ID of the product in the catalog.
    pub product_id: ProductId,
    /// Number of units requested. Must be positive.
    pub quantity: Quantity,
}

/// Product selections submitted for a new order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateOrderCommand {
    pub sales_channel: SalesChannel,
    pub fulfillment_method: FulfillmentMethod,
    pub delivery: DeliveryDetails,
    pub customer_id: CustomerId,
    pub items: Vec<RequestedProduct>,
}

impl CreateOrderCommand {
    /// Check input limits and reject duplicate product IDs before contacting Catalog.
    pub fn validate_and_normalize(&mut self, max_items: usize, max_quantity: u32) -> Result<(), OrdersError> {
        // Require a non-nil customer ID and between one and max_items order lines.
        if self.customer_id.as_uuid().is_nil() || self.items.is_empty() || self.items.len() > max_items {
            return Err(OrdersError::Invalid(INVALID_CUSTOMER_OR_ITEM_COUNT));
        }

        if !self.delivery.valid_for(self.fulfillment_method) {
            return Err(OrdersError::Invalid(INVALID_RECIPIENT_OR_ADDRESS));
        }

        // Sorting makes duplicate products adjacent.
        self.items.sort_unstable_by_key(|requested_product| requested_product.product_id);

        // Each line needs a non-nil product ID and a quantity between one and max_quantity.
        let has_invalid_item = self
            .items
            .iter()
            .any(|requested_product| requested_product.product_id.as_uuid().is_nil() || requested_product.quantity.units() > max_quantity);

        // A product may appear only once, even when its requested quantities differ.
        let has_duplicate_product = self.items.windows(2).any(|adjacent_products| adjacent_products[0].product_id == adjacent_products[1].product_id);

        // Reject the entire order if any line is invalid or a product appears twice.
        if has_invalid_item || has_duplicate_product {
            return Err(OrdersError::Invalid(INVALID_ORDER_QUANTITY_OR_DUPLICATE_PRODUCT));
        }

        Ok(())
    }

    /// Match each requested product to its catalog offer and record the checkout prices.
    fn build_order(&self, catalog_products: Vec<CatalogProduct>, terms: CheckoutTerms) -> Result<Order, OrderError> {
        let mut catalog_products_by_id: HashMap<_, _> = catalog_products.into_iter().map(|catalog_product| (catalog_product.id, catalog_product)).collect();
        let mut order_items = Vec::with_capacity(self.items.len());

        for requested_product in &self.items {
            let catalog_product = catalog_products_by_id.remove(&requested_product.product_id).ok_or(OrderError::ProductUnavailable)?;

            order_items.push(OrderItem::from_catalog_product(
                catalog_product,
                requested_product.quantity,
                terms.tax_rate_bps,
            )?);
        }

        Order::create(self.customer_id, order_items, terms)
    }
}

/// Creates orders using current catalog prices.
pub struct CreateOrderCommandHandler {
    pub(crate) db_pool: Arc<DbPool>,
    pub(crate) orders_repository: Arc<dyn OrdersRepository>,
    pub(crate) catalog_client: Arc<dyn CatalogClient>,
    pub(crate) outbox_repository: Arc<dyn OutboxRepository>,
    pub(crate) max_items: NonZeroUsize,
    pub(crate) tax_rate_bps: TaxRate,
    pub(crate) courier_shipping: Money,
    pub(crate) max_quantity: NonZeroU32,
}

impl CreateOrderCommandHandler {
    /// Validates the request and resolves catalog prices before storing the order and its creation event atomically.
    #[tracing::instrument(name = "OrdersUseCase.create_order", skip_all, fields(customer_id = %create_order_command.customer_id))]
    #[transaction_context]
    pub async fn handle(&self, mut create_order_command: CreateOrderCommand) -> Result<Order, OrdersError> {
        create_order_command.validate_and_normalize(self.max_items.get(), self.max_quantity.get())?;

        let product_ids: Vec<_> = create_order_command.items.iter().map(|requested_product| requested_product.product_id).collect();

        let catalog_products = self.catalog_client.lookup_products(&product_ids).await?;

        let terms = CheckoutTerms {
            sales_channel: create_order_command.sales_channel,
            fulfillment_method: create_order_command.fulfillment_method,
            tax_rate_bps: self.tax_rate_bps,
            shipping: match create_order_command.fulfillment_method {
                FulfillmentMethod::Pickup => Money::ZERO,
                FulfillmentMethod::Courier => self.courier_shipping,
            },
        };

        let order = create_order_command.build_order(catalog_products, terms)?;

        let tx = self.db_pool.start_transaction().await?;

        self.orders_repository.insert_order(&order, &create_order_command.delivery).await?;

        self.outbox_repository.create_outbox_event(&OrderOutboxEvent::created(&order)?).await?;

        tx.commit().await?;

        Ok(order)
    }
}

#[cfg(test)]
#[path = "../../../../tests/unit/orders/create_order.rs"]
mod tests;
