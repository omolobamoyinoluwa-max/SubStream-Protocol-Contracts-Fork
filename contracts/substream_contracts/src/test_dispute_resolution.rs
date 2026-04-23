#[cfg(test)]
mod test_dispute_resolution {
    use super::*;
    use soroban_sdk::testutils::{Address as TestAddress, Ledger as TestLedger};
    use soroban_sdk::{vec, Bytes, Env, Symbol};

    fn create_test_env() -> (Env, TestAddress, TestAddress, TestAddress, TestAddress) {
        let env = Env::default();
        env.mock_all_auths();
        
        let admin = TestAddress::generate(&env);
        let user = TestAddress::generate(&env);
        let merchant = TestAddress::generate(&env);
        let token = TestAddress::generate(&env);
        
        (env, admin, user, merchant, token)
    }

    fn setup_contract(env: &Env, admin: &TestAddress, token: &TestAddress) -> TestAddress {
        let contract_id = TestAddress::generate(env);
        env.register_contract(&contract_id, SubStreamContract);
        
        SubStreamContract::initialize(env.clone(), admin.clone());
        
        // Verify merchant
        SubStreamContract::verify_creator(env.clone(), admin.clone(), merchant.clone());
        
        contract_id
    }

    fn create_subscription(env: &Env, user: &TestAddress, merchant: &TestAddress, token: &TestAddress) {
        let amount = 1000;
        let rate_per_second = 1;
        
        SubStreamContract::subscribe(
            env.clone(),
            user.clone(),
            merchant.clone(),
            token.clone(),
            amount,
            rate_per_second,
            None,
        );
    }

    #[test]
    fn test_raise_dispute_within_window() {
        let (env, admin, user, merchant, token) = create_test_env();
        let contract_id = setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        // Simulate some time passing and billing
        env.ledger().set_timestamp(1000);
        
        // Raise dispute within 48-hour window
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        let dispute_id = SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
        
        // Verify dispute was created
        let dispute = SubStreamContract::get_dispute(env.clone(), dispute_id);
        assert_eq!(dispute.user, user.clone());
        assert_eq!(dispute.merchant, merchant.clone());
        assert_eq!(dispute.disputed_amount, disputed_amount);
        assert_eq!(dispute.status, DisputeStatus::Active);
        
        // Verify user has active dispute
        assert!(SubStreamContract::has_active_dispute(
            env.clone(),
            user.clone(),
            merchant.clone()
        ));
        
        // Verify escrow was created
        let escrow_key = DataKey::DisputeEscrow(dispute_id);
        let escrow: DisputeEscrow = env.storage().persistent().get(&escrow_key).unwrap();
        assert_eq!(escrow.amount, disputed_amount);
        assert_eq!(escrow.token, token.clone());
    }

    #[test]
    #[should_panic(expected = "dispute window expired")]
    fn test_raise_dispute_after_window() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        // Simulate time beyond 48-hour window
        env.ledger().set_timestamp(200000); // Way beyond 48 hours
        
        let billing_timestamp = 1000; // Old billing timestamp
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // This should panic
        SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
    }

    #[test]
    #[should_panic(expected = "active dispute already exists")]
    fn test_raise_duplicate_dispute() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Raise first dispute
        SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash.clone(),
        );
        
        // Try to raise second dispute - should panic
        SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
    }

    #[test]
    fn test_resolve_dispute_for_user() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Raise dispute
        let dispute_id = SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
        
        // Create juror signatures for user
        let juror1 = TestAddress::generate(&env);
        let juror2 = TestAddress::generate(&env);
        let juror3 = TestAddress::generate(&env);
        
        let juror_signatures = vec![
            &env,
            JurorSignature {
                juror: juror1.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[1, 2, 3]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror2.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[4, 5, 6]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror3.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[7, 8, 9]),
                signed_at: env.ledger().timestamp(),
            },
        ];
        
        // Resolve dispute for user
        SubStreamContract::resolve_dispute_for_user(env.clone(), dispute_id, juror_signatures);
        
        // Verify dispute is resolved
        let dispute = SubStreamContract::get_dispute(env.clone(), dispute_id);
        assert_eq!(dispute.status, DisputeStatus::Resolved);
        assert_eq!(dispute.verdict, Some(DisputeVerdict::ForUser));
        
        // Verify user no longer has active dispute
        assert!(!SubStreamContract::has_active_dispute(
            env.clone(),
            user.clone(),
            merchant.clone()
        ));
        
        // Verify escrow is cleaned up
        let escrow_key = DataKey::DisputeEscrow(dispute_id);
        assert!(!env.storage().persistent().has(&escrow_key));
    }

    #[test]
    fn test_resolve_dispute_for_merchant() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Raise dispute
        let dispute_id = SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
        
        // Create juror signatures for merchant
        let juror1 = TestAddress::generate(&env);
        let juror2 = TestAddress::generate(&env);
        let juror3 = TestAddress::generate(&env);
        
        let juror_signatures = vec![
            &env,
            JurorSignature {
                juror: juror1.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForMerchant,
                signature: Bytes::from_slice(&env, &[1, 2, 3]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror2.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForMerchant,
                signature: Bytes::from_slice(&env, &[4, 5, 6]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror3.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForMerchant,
                signature: Bytes::from_slice(&env, &[7, 8, 9]),
                signed_at: env.ledger().timestamp(),
            },
        ];
        
        // Resolve dispute for merchant
        SubStreamContract::resolve_dispute_for_merchant(env.clone(), dispute_id, juror_signatures);
        
        // Verify dispute is resolved
        let dispute = SubStreamContract::get_dispute(env.clone(), dispute_id);
        assert_eq!(dispute.status, DisputeStatus::Resolved);
        assert_eq!(dispute.verdict, Some(DisputeVerdict::ForMerchant));
        
        // Verify user no longer has active dispute
        assert!(!SubStreamContract::has_active_dispute(
            env.clone(),
            user.clone(),
            merchant.clone()
        ));
        
        // Verify escrow is cleaned up
        let escrow_key = DataKey::DisputeEscrow(dispute_id);
        assert!(!env.storage().persistent().has(&escrow_key));
    }

    #[test]
    #[should_panic(expected = "insufficient juror signatures")]
    fn test_resolve_dispute_insufficient_signatures() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Raise dispute
        let dispute_id = SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
        
        // Create only 2 juror signatures (less than threshold of 3)
        let juror1 = TestAddress::generate(&env);
        let juror2 = TestAddress::generate(&env);
        
        let juror_signatures = vec![
            &env,
            JurorSignature {
                juror: juror1.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[1, 2, 3]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror2.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[4, 5, 6]),
                signed_at: env.ledger().timestamp(),
            },
        ];
        
        // This should panic due to insufficient signatures
        SubStreamContract::resolve_dispute_for_user(env.clone(), dispute_id, juror_signatures);
    }

    #[test]
    #[should_panic(expected = "juror verdict mismatch")]
    fn test_resolve_dispute_mixed_verdicts() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Raise dispute
        let dispute_id = SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
        
        // Create mixed juror signatures
        let juror1 = TestAddress::generate(&env);
        let juror2 = TestAddress::generate(&env);
        let juror3 = TestAddress::generate(&env);
        
        let juror_signatures = vec![
            &env,
            JurorSignature {
                juror: juror1.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[1, 2, 3]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror2.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[4, 5, 6]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror3.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForMerchant, // Different verdict!
                signature: Bytes::from_slice(&env, &[7, 8, 9]),
                signed_at: env.ledger().timestamp(),
            },
        ];
        
        // This should panic due to mixed verdicts
        SubStreamContract::resolve_dispute_for_user(env.clone(), dispute_id, juror_signatures);
    }

    #[test]
    fn test_overlapping_disputes_isolated() {
        let (env, admin, user1, user2, token) = create_test_env();
        let merchant = TestAddress::generate(&env);
        setup_contract(&env, &admin, &token);
        
        // Verify merchant
        SubStreamContract::verify_creator(env.clone(), admin.clone(), merchant.clone());
        
        // Create subscriptions for two different users
        create_subscription(&env, &user1, &merchant, &token);
        create_subscription(&env, &user2, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount1 = 100;
        let disputed_amount2 = 200;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Raise disputes for both users
        let dispute_id1 = SubStreamContract::raise_dispute(
            env.clone(),
            user1.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount1,
            evidence_hash.clone(),
        );
        
        let dispute_id2 = SubStreamContract::raise_dispute(
            env.clone(),
            user2.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount2,
            evidence_hash,
        );
        
        // Verify both disputes exist and are separate
        let dispute1 = SubStreamContract::get_dispute(env.clone(), dispute_id1);
        let dispute2 = SubStreamContract::get_dispute(env.clone(), dispute_id2);
        
        assert_eq!(dispute1.user, user1.clone());
        assert_eq!(dispute1.disputed_amount, disputed_amount1);
        
        assert_eq!(dispute2.user, user2.clone());
        assert_eq!(dispute2.disputed_amount, disputed_amount2);
        
        // Verify escrow balances are isolated
        let escrow1_key = DataKey::DisputeEscrow(dispute_id1);
        let escrow2_key = DataKey::DisputeEscrow(dispute_id2);
        
        let escrow1: DisputeEscrow = env.storage().persistent().get(&escrow1_key).unwrap();
        let escrow2: DisputeEscrow = env.storage().persistent().get(&escrow2_key).unwrap();
        
        assert_eq!(escrow1.amount, disputed_amount1);
        assert_eq!(escrow2.amount, disputed_amount2);
        
        // Verify each user only has their own dispute
        assert!(SubStreamContract::has_active_dispute(
            env.clone(),
            user1.clone(),
            merchant.clone()
        ));
        assert!(SubStreamContract::has_active_dispute(
            env.clone(),
            user2.clone(),
            merchant.clone()
        ));
        
        // Resolve first dispute
        let juror1 = TestAddress::generate(&env);
        let juror2 = TestAddress::generate(&env);
        let juror3 = TestAddress::generate(&env);
        
        let juror_signatures = vec![
            &env,
            JurorSignature {
                juror: juror1.clone(),
                dispute_id: dispute_id1,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[1, 2, 3]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror2.clone(),
                dispute_id: dispute_id1,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[4, 5, 6]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror3.clone(),
                dispute_id: dispute_id1,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[7, 8, 9]),
                signed_at: env.ledger().timestamp(),
            },
        ];
        
        SubStreamContract::resolve_dispute_for_user(env.clone(), dispute_id1, juror_signatures);
        
        // Verify first dispute is resolved but second remains
        assert!(!SubStreamContract::has_active_dispute(
            env.clone(),
            user1.clone(),
            merchant.clone()
        ));
        assert!(SubStreamContract::has_active_dispute(
            env.clone(),
            user2.clone(),
            merchant.clone()
        ));
        
        // Verify second escrow still exists
        assert!(!env.storage().persistent().has(&escrow1_key));
        assert!(env.storage().persistent().has(&escrow2_key));
    }

    #[test]
    fn test_dispute_bond_requirements() {
        let (env, admin, user, merchant, token) = create_test_env();
        setup_contract(&env, &admin, &token);
        
        // Create subscription
        create_subscription(&env, &user, &merchant, &token);
        
        let billing_timestamp = env.ledger().timestamp();
        let disputed_amount = 100;
        let evidence_hash = Bytes::from_slice(&env, &[1, 2, 3, 4]);
        
        // Check initial balances
        let initial_user_balance = 10000; // Mock initial balance
        let initial_contract_balance = 0;
        
        // Raise dispute (should transfer bond)
        let dispute_id = SubStreamContract::raise_dispute(
            env.clone(),
            user.clone(),
            merchant.clone(),
            billing_timestamp,
            disputed_amount,
            evidence_hash,
        );
        
        // Verify bond was transferred
        let dispute = SubStreamContract::get_dispute(env.clone(), dispute_id);
        assert_eq!(dispute.bond_amount, DISPUTE_BOND_AMOUNT);
        
        // Resolve dispute for user (should return bond)
        let juror1 = TestAddress::generate(&env);
        let juror2 = TestAddress::generate(&env);
        let juror3 = TestAddress::generate(&env);
        
        let juror_signatures = vec![
            &env,
            JurorSignature {
                juror: juror1.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[1, 2, 3]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror2.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[4, 5, 6]),
                signed_at: env.ledger().timestamp(),
            },
            JurorSignature {
                juror: juror3.clone(),
                dispute_id,
                verdict: DisputeVerdict::ForUser,
                signature: Bytes::from_slice(&env, &[7, 8, 9]),
                signed_at: env.ledger().timestamp(),
            },
        ];
        
        SubStreamContract::resolve_dispute_for_user(env.clone(), dispute_id, juror_signatures);
        
        // In a real test, we would verify the bond was returned to the user
        // For now, we just verify the dispute resolution completed successfully
        let resolved_dispute = SubStreamContract::get_dispute(env.clone(), dispute_id);
        assert_eq!(resolved_dispute.status, DisputeStatus::Resolved);
    }
}
