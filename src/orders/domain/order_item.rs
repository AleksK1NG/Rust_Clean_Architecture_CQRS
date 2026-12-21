use super::{Currency, Money, ORDER_CURRENCY, OrderError, OrderItemId, ProductId, Quantity, Sku, TaxRate};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderItem {
    pub product_id: ProductId,
    pub id: OrderItemId,
    pub sku: Sku,
    pub title: String,
    pub description: String,
    pub brand: String,
    pub model: String,
    pub category: String,
    pub image_urls: Vec<String>,
    pub attributes: std::collections::BTreeMap<String, String>,
    pub list_price: Money,
    pub unit_price: Money,
    pub quantity: Quantity,
    pub subtotal: Money,
    pub discount: Money,
    pub tax: Money,
    pub total: Money,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CatalogProduct {
    pub id: ProductId,
    pub sku: Sku,
    pub title: String,
    pub description: String,
    pub brand: String,
    pub model: String,
    pub category: String,
    pub image_urls: Vec<String>,
    pub attributes: std::collections::BTreeMap<String, String>,
    pub list_price: Money,
    pub unit_price: Money,
    pub currency: Currency,
    pub available: bool,
}

impl OrderItem {
    pub(crate) fn from_catalog_product(offer: CatalogProduct, quantity: Quantity, tax_rate_bps: TaxRate) -> Result<Self, OrderError> {
        if !offer.available || offer.currency.as_str() != ORDER_CURRENCY || offer.list_price < offer.unit_price {
            return Err(OrderError::ProductUnavailable);
        }

        let (subtotal, discount, tax, total) = line_amounts(offer.list_price, offer.unit_price, quantity, tax_rate_bps)?;

        let item = Self {
            id: Uuid::now_v7().into(),
            product_id: offer.id,
            sku: offer.sku,
            title: offer.title,
            description: offer.description,
            brand: offer.brand,
            model: offer.model,
            category: offer.category,
            image_urls: offer.image_urls,
            attributes: offer.attributes,
            list_price: offer.list_price,
            unit_price: offer.unit_price,
            quantity,
            subtotal,
            discount,
            tax,
            total,
        };
        item.validate(tax_rate_bps).map_err(|error| match error {
            OrderError::InvalidSnapshot => OrderError::ProductUnavailable,
            other => other,
        })?;

        Ok(item)
    }

    pub(super) fn validate(&self, tax_rate_bps: TaxRate) -> Result<(), OrderError> {
        if self.id.as_uuid().is_nil()
            || self.product_id.as_uuid().is_nil()
            || self.list_price < self.unit_price
            || [&self.title, &self.description, &self.brand, &self.model, &self.category].iter().any(|field| field.trim().is_empty())
            || self.image_urls.is_empty()
            || self.image_urls.iter().any(|url| !url.starts_with("http://") && !url.starts_with("https://"))
        {
            return Err(OrderError::InvalidSnapshot);
        }

        // Bound the entire escaped JSON line, including attributes and the gallery.
        let encoded = serde_json::to_vec(self).map_err(|_| OrderError::InvalidSnapshot)?;
        if encoded.len() > 16 * 1024 {
            return Err(OrderError::InvalidSnapshot);
        }

        let amounts = line_amounts(self.list_price, self.unit_price, self.quantity, tax_rate_bps)?;
        if amounts != (self.subtotal, self.discount, self.tax, self.total) {
            return Err(OrderError::InvalidSnapshot);
        }

        Ok(())
    }
}

fn line_amounts(list_price: Money, unit_price: Money, quantity: Quantity, tax_rate_bps: TaxRate) -> Result<(Money, Money, Money, Money), OrderError> {
    let subtotal = list_price.for_quantity(quantity)?;
    let taxable = unit_price.for_quantity(quantity)?;
    let discount = subtotal.checked_sub(taxable)?;

    let tax = taxable.tax(tax_rate_bps)?;
    let total = taxable.checked_add(tax)?;

    Ok((subtotal, discount, tax, total))
}
