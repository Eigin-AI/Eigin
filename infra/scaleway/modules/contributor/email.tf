locals {
  email_domain = "eigin.ai"
  email_sender = "contribute@${local.email_domain}"
}

variable "email_project_id" {
  description = "Project that owns the existing verified eigin.ai TEM domain."
  type        = string
  validation {
    condition     = can(regex("^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$", var.email_project_id))
    error_message = "Set CONTRIBUTORS_TEM_PROJECT_ID in the untracked root .env to the project owning the verified TEM domain."
  }
}

# Read the shared registration without taking ownership of its lifecycle or DNS.
data "scaleway_tem_domain" "portal" {
  project_id = var.email_project_id
  region     = "fr-par"
  name       = local.email_domain
}

resource "scaleway_iam_application" "email" {
  name = "${var.project_name}-email"
}

resource "scaleway_iam_policy" "email" {
  name           = "${var.project_name}-email"
  application_id = scaleway_iam_application.email.id

  rule {
    project_ids          = [var.email_project_id]
    permission_set_names = ["TransactionalEmailEmailApiCreate"]
  }
}

resource "scaleway_iam_api_key" "email" {
  application_id     = scaleway_iam_application.email.id
  default_project_id = var.email_project_id
  expires_at         = timeadd(timestamp(), "8760h")

  lifecycle {
    ignore_changes = [expires_at]
  }
}

output "email_dns" {
  description = "Public TEM verification values. Merge SPF with existing senders; preserve inbound MX and the existing DMARC policy."
  value = {
    domain    = data.scaleway_tem_domain.portal.name
    domain_id = data.scaleway_tem_domain.portal.id
    region    = data.scaleway_tem_domain.portal.region
    sender    = local.email_sender
    status    = data.scaleway_tem_domain.portal.status
    spf_include = {
      name  = local.email_domain
      type  = "TXT"
      value = data.scaleway_tem_domain.portal.spf_config
    }
    dkim = {
      name  = data.scaleway_tem_domain.portal.dkim_name
      type  = "TXT"
      value = data.scaleway_tem_domain.portal.dkim_config
    }
  }
}
