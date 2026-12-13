resource "scaleway_account_project" "eigin" {
  name = var.project_name
}

module "relay" {
  model_health_interval_seconds = var.model_health_interval_seconds
  source                        = "./modules/relay"

  relay_src_dir     = "${path.root}/${var.relay_src_dir}"
  project_name      = var.project_name
  scw_secret_key    = var.scw_secret_key
  scw_project_id    = scaleway_account_project.eigin.id
  scw_region        = var.scw_region
  staan_api_key     = var.staan_api_key
  monthly_pool_size = var.monthly_pool_size
  min_scale         = var.min_scale
  max_scale         = var.max_scale

  # Model-asset mirror — bucket + identities live in the relay module (only the
  # relay reads it, like the database). Presign lifetime is the one knob to expose.
  presign_expiry_seconds = var.presign_expiry_seconds

  # Inference proxy — provider API keys map provider IDs to their keys
  provider_api_keys = var.provider_api_keys

  apple_bundle_id                   = var.apple_bundle_id
  apple_environments                = var.apple_environments
  apple_app_apple_id                = var.apple_app_apple_id
  starter_credit_amount             = var.starter_credit_amount
  starter_validity_days             = var.starter_validity_days
  starter_production_credit_cap     = var.starter_production_credit_cap
  starter_sandbox_credit_cap        = var.starter_sandbox_credit_cap
  sandbox_monthly_credit_budget     = var.sandbox_monthly_credit_budget
  eigin_relay_secondary_key         = var.eigin_relay_secondary_key
  token_encryption_secondary_key    = var.token_encryption_secondary_key
  grant_issuer                      = var.grant_issuer
  token_rate_limit_requests         = var.token_rate_limit_requests
  token_rate_limit_window_seconds   = var.token_rate_limit_window_seconds
  ip_rate_limit_requests            = var.ip_rate_limit_requests
  ip_rate_limit_window_seconds      = var.ip_rate_limit_window_seconds
  trusted_proxy_hops                = var.trusted_proxy_hops
  webhook_rate_limit_requests       = var.webhook_rate_limit_requests
  webhook_rate_limit_window_seconds = var.webhook_rate_limit_window_seconds
}

# Website resources belong only to the existing production workspace/state.
module "website" {
  source = "./modules/website"
  count  = terraform.workspace == "production" ? 1 : 0

  project_name = "${var.project_name}-website"
  region       = var.scw_region
  domains      = var.website_domains
}

module "contributor" {
  source = "./modules/contributor"
  count  = terraform.workspace == "production" ? 1 : 0

  project_name     = "${var.project_name}-contributor"
  oauth            = var.contributor_oauth
  email_project_id = var.contributor_email_project_id
  region           = var.scw_region
}
