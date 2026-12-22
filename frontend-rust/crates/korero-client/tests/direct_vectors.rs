use korero_client::direct::crypto::{decrypt_attachment, ContactProofContext, Conversation};
use korero_client::direct::{DirectMessage, DirectPeer};
use korero_client::identity::decode_base64url;
use korero_client::Identity;
use serde_json::json;

#[test]
fn reads_packets_and_safety_codes_from_the_typescript_sdk() {
    // Generated with sdk/src/direct-crypto.ts using the same two fixed seeds.
    let alice = Identity::from_seed([1; 32]);
    let bob = Identity::from_seed([2; 32]);
    let message: DirectMessage = serde_json::from_value(json!({
        "id": "10222dfa-14b8-4d38-a59b-6dd795cc43d7",
        "senderId": "alice",
        "recipientId": "bob",
        "createdAt": 1,
        "nonce": "G4ih7COlpcw4Rt2-",
        "ciphertext": "MzpUUf7UvfodesJCF7LoRycvEjK8sNV528eb7Q",
        "signature": "pPSH4ikugrGf7PO2yODcdYnWqw_Kx9ShYt7E7QwcfH1cn0Ot9oi-e7MzhICTGDqziBGM38kNI7q4-SxpdEtpCQ"
    })).unwrap();
    let peer = DirectPeer {
        account_id: "alice".into(), display_name: "Alice".into(),
        public_key: alice.public_key(), own_public_key: bob.public_key(),
    };
    let conversation = Conversation::new("server", "bob", bob.clone(), &peer).unwrap();
    assert_eq!(conversation.safety_code(), "d6995ca4c012e27db14afa98ddeff5fe");
    assert_eq!(conversation.decrypt(&message).unwrap(), "Kia ora 👋");

    let wrong_server = Conversation::new("other server", "bob", bob.clone(), &peer).unwrap();
    assert!(wrong_server.decrypt(&message).is_err());
    let mut damaged = message;
    damaged.ciphertext.replace_range(..1, "N");
    assert!(conversation.decrypt(&damaged).is_err());
    let mut wrong_owner = peer;
    wrong_owner.own_public_key = alice.public_key();
    assert!(Conversation::new("server", "bob", bob, &wrong_owner).is_err());
}

#[test]
fn verifies_typescript_contact_proof_for_its_original_route() {
    let bob = Identity::from_seed([2; 32]);
    let signature = "Bd_E89JJWvDkIsdP6jyf1I8QkcBT2p9oFeXYLBG89whvl_B4Yk61o5UPIduHyGVgFze0zvoBWDIf6BSiw2ovBA";
    let proof = ContactProofContext {
        origin: "https://server.example", server_id: "server",
        requester_id: "alice", holder_id: "bob",
        nonce: "AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM",
    };
    assert_eq!(proof.sign(&bob).unwrap(), signature);
    assert!(proof.verify(&bob.public_key(), signature));
    assert!(!ContactProofContext { origin: "https://other.example", ..proof }.verify(&bob.public_key(), signature));
}

#[test]
fn opens_an_encrypted_file_from_the_typescript_sdk() {
    let key = "92IFOEj5GyewDCi2FaDDGGOLJO1ZcjOH_hFzuHVLNck";
    let mut data = decode_base64url("ZR06yT3ovE1_mkoEZmhqYl1pShh7xMzvlJpczmupUtQB").unwrap();
    assert_eq!(decrypt_attachment(key, &data).unwrap(), b"hello");
    data[12] ^= 1;
    assert!(decrypt_attachment(key, &data).is_err());
}
