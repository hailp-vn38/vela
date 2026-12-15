//! The read side of the gateway pools: each vendor's accounts and the models it serves. Models are
//! rows of `llm_gateway_models`; this module never writes them.

use sqlx::SqlitePool;

use crate::services::llm_gateway::{
    GatewayAccountStatus, GatewayBinding, GatewayError, GatewayModelView, GatewayModels,
    GatewayPoolDetailView, GatewayVendor, GatewayVendorInfo, LlmGatewayHub,
};

/// Pool summaries over the hub's accounts and the model rows.
pub struct PoolModels<'a> {
    hub: &'a LlmGatewayHub,
    pool: Option<&'a SqlitePool>,
}

impl<'a> PoolModels<'a> {
    pub fn new(hub: &'a LlmGatewayHub, pool: Option<&'a SqlitePool>) -> Self {
        Self { hub, pool }
    }

    /// Every vendor with its model rows. Without readable rows the models are empty.
    pub async fn list_vendors_detailed(&self) -> Vec<GatewayVendorInfo> {
        let mut vendors = self.hub.list_vendors();
        let all_models = self.models().await.unwrap_or_default();
        for info in &mut vendors {
            let vendor_models: Vec<GatewayModelView> = all_models
                .iter()
                .filter(|m| m.vendor == info.vendor)
                .cloned()
                .collect();
            info.model_count = vendor_models.len();
            info.models = vendor_models;
        }
        vendors
    }

    pub async fn get_pool_detail(
        &self,
        vendor: GatewayVendor,
    ) -> Result<GatewayPoolDetailView, GatewayError> {
        let accounts = self.hub.list_accounts(Some(vendor)).await?;
        let models: Vec<GatewayModelView> = self
            .models()
            .await?
            .into_iter()
            .filter(|m| m.vendor == vendor)
            .collect();
        let total_accounts = accounts.len();
        let active_accounts = accounts
            .iter()
            .filter(|a| {
                a.enabled
                    && a.status == GatewayAccountStatus::Active
                    && a.cooldown_remaining_secs == 0
            })
            .count();
        let cooling_down_accounts = accounts
            .iter()
            .filter(|a| a.cooldown_remaining_secs > 0)
            .count();
        let reauth_required_accounts = accounts
            .iter()
            .filter(|a| a.status == GatewayAccountStatus::ReauthRequired)
            .count();
        let disabled_accounts = accounts
            .iter()
            .filter(|a| !a.enabled || a.status == GatewayAccountStatus::Disabled)
            .count();

        Ok(GatewayPoolDetailView {
            vendor,
            display_name: vendor.display_name().to_owned(),
            login_mode: vendor.login_mode(),
            default_base_url: vendor.default_base_url().to_owned(),
            pool_binding: GatewayBinding::Pool(vendor),
            total_accounts,
            active_accounts,
            cooling_down_accounts,
            reauth_required_accounts,
            disabled_accounts,
            accounts,
            models,
            preset_models: vendor.preset_models(),
        })
    }

    async fn models(&self) -> Result<Vec<GatewayModelView>, GatewayError> {
        let Some(pool) = self.pool else {
            return Ok(Vec::new());
        };
        Ok(GatewayModels::new(Some(pool.clone()))
            .list()
            .await?
            .iter()
            .map(GatewayModelView::from)
            .collect())
    }
}
