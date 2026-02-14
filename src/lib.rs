//! Solana Transfers Substreams - System Program transfer extraction.

extern crate prost;

mod pb;

use substreams::errors::Error;
use substreams_solana::pb::sf::solana::r#type::v1::Block;

use crate::pb::transfers::v1::{Transfer, Transfers};

/// System Program ID (32 zero bytes); base58: 11111111111111111111111111111111
const SYSTEM_PROGRAM_ID: [u8; 32] = [0u8; 32];

/// Transfer instruction discriminant (SystemInstruction::Transfer = 2)
const SYSTEM_TRANSFER: u8 = 2;

/// Unified view over CompiledInstruction and InnerInstruction
struct InstructionView<'a> {
    program_id_index: u8,
    accounts: &'a Vec<u8>,
    data: &'a Vec<u8>,
}

#[substreams::handlers::map]
fn map_block(block: Block) -> Result<Transfers, Error> {
    let mut transfers = Vec::new();

    for txn in block.transactions() {
        // IMPORTANT: this returns Vec<&Vec<u8>>
        let acct_keys = txn.resolved_accounts();

        let Some(tx) = txn.transaction.as_ref() else { continue };
        let Some(msg) = tx.message.as_ref() else { continue };

        // Top-level instructions
        for inst in &msg.instructions {
            let view = InstructionView {
                program_id_index: inst.program_id_index as u8,
                accounts: &inst.accounts,
                data: &inst.data,
            };

            if let Some(t) = try_decode_transfer(&view, &acct_keys) {
                transfers.push(t);
            }
        }

        // Inner instructions
        if let Some(meta) = txn.meta.as_ref() {
            for inner in &meta.inner_instructions {
                for inst in &inner.instructions {
                    let view = InstructionView {
                        program_id_index: inst.program_id_index as u8,
                        accounts: &inst.accounts,
                        data: &inst.data,
                    };

                    if let Some(t) = try_decode_transfer(&view, &acct_keys) {
                        transfers.push(t);
                    }
                }
            }
        }
    }

    Ok(Transfers { transfers })
}

/// NOTE: acct_keys type MUST be &[&Vec<u8>]
fn try_decode_transfer(
    inst: &InstructionView<'_>,
    acct_keys: &[&Vec<u8>],
) -> Option<Transfer> {
    let prog_idx = inst.program_id_index as usize;
    if prog_idx >= acct_keys.len() {
        return None;
    }

    // Check System Program
    if acct_keys[prog_idx].as_slice() != SYSTEM_PROGRAM_ID {
        return None;
    }

    // Instruction data: [discriminant, lamports (u64 LE)]
    let data = inst.data;
    if data.len() < 9 || data[0] != SYSTEM_TRANSFER {
        return None;
    }

    let lamports = u64::from_le_bytes(data[1..9].try_into().ok()?);

    // Accounts: [from, to]
    let acc = inst.accounts;
    if acc.len() < 2 {
        return None;
    }

    let from_idx = acc[0] as usize;
    let to_idx = acc[1] as usize;

    if from_idx >= acct_keys.len() || to_idx >= acct_keys.len() {
        return None;
    }

    Some(Transfer {
        from: substreams_solana::base58::encode(acct_keys[from_idx]),
        to: substreams_solana::base58::encode(acct_keys[to_idx]),
        amount: lamports,
    })
}
