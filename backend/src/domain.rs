use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Debit,
    Credit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posting {
    pub side: Side,
    pub amount_minor: i64,
}

pub fn validate_amount(amount_minor: i64) -> Result<(), &'static str> {
    if amount_minor <= 0 {
        return Err("Amount must be a positive number of minor currency units.");
    }
    Ok(())
}

pub fn validate_balanced(postings: &[Posting]) -> Result<(), &'static str> {
    if postings.len() < 2 {
        return Err("A journal requires at least two entries.");
    }
    let mut debits: i128 = 0;
    let mut credits: i128 = 0;
    for posting in postings {
        validate_amount(posting.amount_minor)?;
        match posting.side {
            Side::Debit => debits += i128::from(posting.amount_minor),
            Side::Credit => credits += i128::from(posting.amount_minor),
        }
    }
    if debits != credits {
        return Err("Journal debits and credits must balance.");
    }
    Ok(())
}

pub fn validate_transfer_limits(
    amount_minor: i64,
    single_limit_minor: i64,
    daily_limit_minor: i64,
    already_sent_today_minor: i64,
) -> Result<(), &'static str> {
    validate_amount(amount_minor)?;
    if single_limit_minor <= 0 || daily_limit_minor <= 0 || already_sent_today_minor < 0 {
        return Err("Transfer limits are not configured correctly.");
    }
    if amount_minor > single_limit_minor {
        return Err("This transfer exceeds the single-transfer limit.");
    }
    let projected = i128::from(already_sent_today_minor) + i128::from(amount_minor);
    if projected > i128::from(daily_limit_minor) {
        return Err("This transfer exceeds the remaining daily limit.");
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    #[serde(rename = "appId")]
    pub app_id: String,
    #[serde(rename = "openId")]
    pub open_id: String,
    pub exp: usize,
    pub iat: usize,
    #[serde(default)]
    pub jti: String,
    #[serde(default)]
    pub csrf: String,
    #[serde(default, rename = "aegisSession")]
    pub aegis_session: bool,
}

pub fn validate_claims_for_project(
    claims: &SessionClaims,
    project_id: &str,
    now: usize,
) -> Result<(), &'static str> {
    if claims.app_id != project_id {
        return Err("Session belongs to another project.");
    }
    if claims.open_id.trim().is_empty() {
        return Err("Session has no platform identity.");
    }
    if claims.exp <= now {
        return Err("Session has expired.");
    }
    if claims.iat > now.saturating_add(60) {
        return Err("Session issue time is invalid.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ledger_balances_only_equal_positive_entries() {
        let good = [
            Posting {
                side: Side::Debit,
                amount_minor: 2_500,
            },
            Posting {
                side: Side::Credit,
                amount_minor: 2_500,
            },
        ];
        assert_eq!(validate_balanced(&good), Ok(()));
        let unbalanced = [
            Posting {
                side: Side::Debit,
                amount_minor: 2_500,
            },
            Posting {
                side: Side::Credit,
                amount_minor: 2_499,
            },
        ];
        assert!(validate_balanced(&unbalanced).is_err());
        assert!(validate_balanced(&good[..1]).is_err());
    }

    #[test]
    fn amounts_must_be_positive_integer_minor_units() {
        assert!(validate_amount(1).is_ok());
        assert!(validate_amount(0).is_err());
        assert!(validate_amount(-1).is_err());
    }

    #[test]
    fn transfer_limits_check_single_and_daily_caps_without_overflow() {
        assert!(validate_transfer_limits(400, 500, 1_000, 500).is_ok());
        assert!(validate_transfer_limits(501, 500, 1_000, 0).is_err());
        assert!(validate_transfer_limits(501, 700, 1_000, 500).is_err());
        assert!(validate_transfer_limits(i64::MAX, i64::MAX, i64::MAX, 1).is_err());
    }

    #[test]
    fn project_bound_session_claims_require_identity_and_unexpired_time() {
        let claims = SessionClaims {
            app_id: "project-1".into(),
            open_id: "platform-user".into(),
            exp: 2_000,
            iat: 1_000,
            jti: "session-id".into(),
            csrf: "csrf-secret".into(),
            aegis_session: true,
        };
        assert!(validate_claims_for_project(&claims, "project-1", 1_500).is_ok());
        assert!(validate_claims_for_project(&claims, "other-project", 1_500).is_err());
        assert!(validate_claims_for_project(&claims, "project-1", 2_000).is_err());
        let mut malformed = claims;
        malformed.open_id.clear();
        assert!(validate_claims_for_project(&malformed, "project-1", 1_500).is_err());
    }

    #[test]
    fn gateway_claims_need_no_application_session_fields() {
        let claims = SessionClaims {
            app_id: "project-1".into(),
            open_id: "platform-user".into(),
            exp: 2_000,
            iat: 1_000,
            jti: String::new(),
            csrf: String::new(),
            aegis_session: false,
        };
        assert_eq!(
            validate_claims_for_project(&claims, "project-1", 1_500),
            Ok(())
        );
    }
}
