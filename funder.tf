terraform {
  # 1.10 is the floor for use_lockfile below.
  required_version = ">= 1.10"

  required_providers {
    aws = {
      source  = "hashicorp/aws"
      version = "~> 6.37"
    }
  }

  backend "s3" {
    bucket = "jluszcz-tf-state"
    key    = "funder"
    region = "us-east-2"

    # S3-native locking; no DynamoDB table required.
    use_lockfile = true
  }
}

variable "aws_region" {
  type    = string
  default = "us-east-2"
}

provider "aws" {
  region = var.aws_region

  default_tags {
    tags = {
      ManagedBy = "terraform"
      Repo      = "Funder"
    }
  }
}

data "aws_caller_identity" "current" {}

/**************************************
* Backup Bucket
**************************************/

# Composed from the caller's own account and region rather than chosen, which is
# what lets it be written in a public repository: a chosen name would say where
# the owner's holdings are backed up, while this one is legible only to whoever
# already holds the profile.
resource "aws_s3_bucket" "backup" {
  bucket           = format("funder-%s-%s-an", data.aws_caller_identity.current.account_id, var.aws_region)
  bucket_namespace = "account-regional"
}

resource "aws_s3_bucket_public_access_block" "backup" {
  bucket = aws_s3_bucket.backup.id

  block_public_acls       = true
  block_public_policy     = true
  ignore_public_acls      = true
  restrict_public_buckets = true
}

# The AWS-managed aws/s3 key, stated rather than left to the account default,
# because the IAM policy below leans on it: that key's own policy grants
# same-account principals use of it via kms:ViaService, so the backup identity
# needs no kms:GenerateDataKey grant.
resource "aws_s3_bucket_server_side_encryption_configuration" "backup" {
  bucket = aws_s3_bucket.backup.id

  rule {
    apply_server_side_encryption_by_default {
      sse_algorithm = "aws:kms"
    }
    bucket_key_enabled = true

    # Declared to match what S3 already enforces; left out, the provider
    # plans it away on every run.
    blocked_encryption_types = ["SSE-C"]
  }
}

# A whole-bucket resource, which is why the bucket is this application's own.
resource "aws_s3_bucket_lifecycle_configuration" "backup" {
  bucket = aws_s3_bucket.backup.id

  rule {
    id     = "expire"
    status = "Enabled"

    filter {}

    expiration {
      days = 548
    }
  }

  rule {
    id     = "expire-noncurrent"
    status = "Enabled"

    filter {}

    noncurrent_version_expiration {
      noncurrent_days = 30
    }
  }

  rule {
    id     = "abort-mpu"
    status = "Enabled"

    filter {}

    abort_incomplete_multipart_upload {
      days_after_initiation = 7
    }
  }
}

/**************************************
* Backup IAM User
**************************************/

resource "aws_iam_user" "funder" {
  name = "funder"
}

resource "aws_iam_access_key" "funder" {
  user = aws_iam_user.funder.name
}

data "aws_iam_policy_document" "funder" {
  # PutObject and nothing else. The key is long-lived and unattended, so the
  # policy is what bounds it: a stolen key can add objects, but cannot read,
  # overwrite, or delete a backup, or list the bucket. Restores run under the owner's own
  # identity.
  #
  # The whole bucket rather than a prefix: it holds nothing but backups, and a
  # prefix here would have to match
  # `jluszcz_finance_utils::backup::Spec::key_for` with nothing tying the two
  # together but `AccessDenied`.
  statement {
    actions   = ["s3:PutObject"]
    resources = ["${aws_s3_bucket.backup.arn}/*"]

    # Only with `If-None-Match: *`, so a put can create a backup but never
    # replace one. Without it the bucket has no versioning to fall back on,
    # and an overwrite would destroy a backup as surely as a delete.
    condition {
      test     = "Null"
      variable = "s3:if-none-match"
      values   = ["false"]
    }
  }
}

resource "aws_iam_user_policy" "funder" {
  name   = "funder"
  user   = aws_iam_user.funder.name
  policy = data.aws_iam_policy_document.funder.json
}

/**************************************
* Backup Role (IAM Roles Anywhere)
**************************************/

# Assumed through IAM Roles Anywhere with the Mac's keychain certificate
# (dotfiles' roles-anywhere-cert), so the upload gets one-hour credentials and
# nothing long-lived exists to steal. Same policy as the user above.

data "aws_ssm_parameter" "trust_anchor_arn" {
  # Published by the AmazonWebServices repo.
  name = "/roles-anywhere/trust-anchor-arn"
}

resource "aws_iam_role" "backup" {
  name = "funder.backup"

  assume_role_policy = jsonencode({
    Version = "2012-10-17"
    Statement = [
      {
        Effect    = "Allow"
        Principal = { Service = "rolesanywhere.amazonaws.com" }
        Action    = ["sts:AssumeRole", "sts:TagSession", "sts:SetSourceIdentity"]
        Condition = {
          # Only this account's laptop anchor, and only the backup certificate
          # it issues: another certificate from the same CA gets nothing here.
          ArnEquals = {
            "aws:SourceArn" = data.aws_ssm_parameter.trust_anchor_arn.insecure_value
          }
          StringEquals = {
            "aws:PrincipalTag/x509Subject/CN" = "finance-backup"
          }
        }
      }
    ]
  })
}

resource "aws_iam_role_policy" "backup" {
  name   = "backup"
  role   = aws_iam_role.backup.name
  policy = data.aws_iam_policy_document.funder.json
}

resource "aws_rolesanywhere_profile" "backup" {
  name      = "funder"
  enabled   = true
  role_arns = [aws_iam_role.backup.arn]
}

# What the `credential_process` line in the AWS profile names.
output "backup_role_arn" {
  value = aws_iam_role.backup.arn
}

output "backup_profile_arn" {
  value = aws_rolesanywhere_profile.backup.arn
}

# What goes in config.toml's `bucket`.
output "backup_bucket" {
  value = aws_s3_bucket.backup.bucket
}

output "funder_access_key_id" {
  value = aws_iam_access_key.funder.id
}

# Otherwise reachable only by reading raw state.
output "funder_access_key_secret" {
  value     = aws_iam_access_key.funder.secret
  sensitive = true
}
