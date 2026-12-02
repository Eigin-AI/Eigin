output "project_id" {
  description = "Scaleway project ID created by Terraform"
  value       = scaleway_account_project.eigin.id
}

output "service_url" {
  description = "Public URL of the deployed relay container"
  value       = module.relay.service_url
}

output "registry_endpoint" {
  description = "Container registry endpoint"
  value       = module.relay.registry_endpoint
}

output "grant_private_key_pem" {
  description = "Ed25519 private key (PEM) for signing credit grants in this environment"
  value       = module.relay.grant_private_key_pem
  sensitive   = true
}

output "eigin_relay_primary_key" {
  description = "Generated primary x-eigin-key for this environment; configure clients with it"
  value       = module.relay.eigin_relay_primary_key
  sensitive   = true
}

output "token_encryption_key" {
  description = "Current token encryption key (base64). Read during a rotation to seed the secondary and feed the rotate-key sweep."
  value       = module.relay.token_encryption_key
  sensitive   = true
}

output "database_url" {
  description = "Relay database connection string. Used by the rotate-key tool during a token-key rotation."
  value       = module.relay.database_url
  sensitive   = true
}

output "assets_bucket" {
  description = "Name of the model-asset mirror bucket"
  value       = module.relay.assets_bucket
}

output "assets_write_access_key" {
  description = "Access key for the asset-upload identity (runbook use only)"
  value       = module.relay.assets_write_access_key
  sensitive   = true
}

output "assets_write_secret_key" {
  description = "Secret key for the asset-upload identity (runbook use only)"
  value       = module.relay.assets_write_secret_key
  sensitive   = true
}

output "website_bucket_name" {
  description = "Website publishing bucket (production only)."
  value       = try(module.website[0].bucket_name, null)
}

output "website_s3_endpoint" {
  description = "Website S3-compatible upload endpoint."
  value       = try(module.website[0].s3_endpoint, null)
}

output "website_preview_url" {
  description = "Generated website HTTPS endpoint used for release verification."
  value       = try(module.website[0].preview_url, null)
}

output "website_upload_access_key" {
  description = "Website publisher access key; consumed by the local tools CLI."
  value       = try(module.website[0].upload_access_key, null)
  sensitive   = true
}

output "website_upload_secret_key" {
  description = "Website publisher secret key; consumed by the local tools CLI."
  value       = try(module.website[0].upload_secret_key, null)
  sensitive   = true
}

output "contributor_release" {
  description = "Non-secret deployment identifiers for the operator release command."
  value       = try(module.contributor[0].release, null)
}

output "contributor_email_dns" {
  description = "Public DNS verification values for contributor email (production only)."
  value       = try(module.contributor[0].email_dns, null)
}
