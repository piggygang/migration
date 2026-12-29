//! The collection's root as mainnet has it: the first vault of a Squads v4
//! multisig, here with members of the tests' own. Opening and closing
//! migrations are vault transactions of that multisig, run by the Squads
//! program that mainnet runs, from `tests/fixtures`: what it accepts here it
//! accepts there.
//!
//! The instructions are built by hand. Squads' own crate is on an older
//! Solana SDK, and the workspace has one.

use {
    crate::{
        core,
        harness::{fixture_account, load_program, Sent, Test, LAMPORTS_PER_SOL},
    },
    anchor_lang::{
        prelude::Pubkey,
        solana_program::instruction::{AccountMeta, Instruction},
        system_program, AnchorSerialize,
    },
    litesvm::types::FailedTransactionMetadata,
    solana_keypair::Keypair,
    solana_signer::Signer,
};

/// Squads v4, at the same address on every cluster.
pub const ID: Pubkey = Pubkey::from_str_const("SQDS4ep65T869zMMBKyuUq6aD6EgTu8psMjkvj52pCf");

// Squads' seeds. Every address of the program starts with the first.
const SEED_PREFIX: &[u8] = b"multisig";
const SEED_VAULT: &[u8] = b"vault";
const SEED_TRANSACTION: &[u8] = b"transaction";
const SEED_PROPOSAL: &[u8] = b"proposal";

// Discriminators: the first 8 bytes of `sha256("global:<name>")`, as for any
// Anchor program.
const VAULT_TRANSACTION_CREATE: [u8; 8] = [48, 250, 78, 168, 208, 226, 218, 211];
const PROPOSAL_CREATE: [u8; 8] = [220, 60, 73, 224, 30, 108, 79, 159];
const PROPOSAL_APPROVE: [u8; 8] = [144, 37, 164, 136, 188, 216, 42, 248];
const VAULT_TRANSACTION_EXECUTE: [u8; 8] = [194, 8, 161, 87, 153, 164, 25, 171];

// A `Multisig` account, as Squads lays it out: its discriminator, its create
// key and its config authority, then the threshold, the time lock and the
// count of its transactions. After two more fields come the members, each a
// key and a byte of permissions.
const THRESHOLD_AT: usize = 72;
const TRANSACTION_INDEX_AT: usize = 78;
const RENT_COLLECTOR_AT: usize = 94;
const MEMBER_LEN: usize = 33;
/// Initiate, vote and execute: a member's whole say.
const ALL_PERMISSIONS: u8 = 0b111;

fn address(seeds: &[&[u8]]) -> Pubkey {
    Pubkey::find_program_address(seeds, &ID).0
}

/// A Squads instruction: its discriminator, then its arguments in Borsh.
fn instruction(
    discriminator: [u8; 8],
    arguments: &impl AnchorSerialize,
    accounts: Vec<AccountMeta>,
) -> Instruction {
    let mut data = discriminator.to_vec();
    arguments.serialize(&mut data).unwrap();
    Instruction::new_with_bytes(ID, &data, accounts)
}

/// A vault transaction's message, in Squads' own compact form, and its
/// account keys as `vault_transaction_execute` takes them: in the message's
/// order, each with whether the message writes it.
///
/// The keys come as in a Solana transaction: the signers that are written,
/// the other signers, what else is written, then what is only read, the
/// programs among it. `vault` signs inside Squads. Any other signer of the
/// message, such as a member that pays an account's rent, has to sign the
/// transaction that executes it.
fn compile(vault: Pubkey, instructions: &[Instruction]) -> (Vec<u8>, Vec<AccountMeta>) {
    // Each key once, with everything any instruction asks of it.
    let mut metas: Vec<AccountMeta> = Vec::new();
    let named = instructions.iter().flat_map(|instruction| {
        instruction
            .accounts
            .iter()
            .cloned()
            .chain([AccountMeta::new_readonly(instruction.program_id, false)])
    });
    for meta in named {
        match metas.iter_mut().find(|each| each.pubkey == meta.pubkey) {
            Some(each) => {
                each.is_signer |= meta.is_signer;
                each.is_writable |= meta.is_writable;
            }
            None => metas.push(meta),
        }
    }
    // A stable sort: within a group the keys stay in the order they came.
    metas.sort_by_key(|meta| (!meta.is_signer, !meta.is_writable));
    let count = |wanted: &dyn Fn(&AccountMeta) -> bool| {
        u8::try_from(metas.iter().filter(|meta| wanted(meta)).count()).unwrap()
    };
    let index = |key: &Pubkey| {
        u8::try_from(metas.iter().position(|meta| meta.pubkey == *key).unwrap()).unwrap()
    };

    // How many keys sign, how many of those are written, and how many of the
    // rest are.
    let mut message = vec![
        count(&|meta| meta.is_signer),
        count(&|meta| meta.is_signer && meta.is_writable),
        count(&|meta| !meta.is_signer && meta.is_writable),
    ];
    message.push(u8::try_from(metas.len()).unwrap());
    for meta in &metas {
        message.extend_from_slice(meta.pubkey.as_ref());
    }
    message.push(u8::try_from(instructions.len()).unwrap());
    for instruction in instructions {
        message.push(index(&instruction.program_id));
        message.push(u8::try_from(instruction.accounts.len()).unwrap());
        message.extend(instruction.accounts.iter().map(|meta| index(&meta.pubkey)));
        message.extend_from_slice(&u16::try_from(instruction.data.len()).unwrap().to_le_bytes());
        message.extend_from_slice(&instruction.data);
    }
    // No address lookup tables.
    message.push(0);

    let accounts = metas
        .into_iter()
        .map(|meta| AccountMeta {
            // The vault is the multisig's own address, which no key signs
            // for: Squads signs for it.
            is_signer: meta.is_signer && meta.pubkey != vault,
            ..meta
        })
        .collect();
    (message, accounts)
}

/// The multisig whose first vault is the root of Piggy Gang's collection, as
/// mainnet has it but for its members: nobody here can sign for the wallets
/// that are its members on mainnet, so the clone names two keys of the
/// test's. One member's approval is enough, as on mainnet.
pub struct Vault {
    /// The vault: the collection's root, and the only address of the
    /// multisig that ever signs.
    pub address: Pubkey,
    /// The multisig account, which holds the members and the threshold.
    pub multisig: Pubkey,
    members: [Keypair; 2],
}

impl Vault {
    /// Loads Squads and puts the clone of the multisig into the VM, at its
    /// mainnet address.
    pub fn new(test: &mut Test) -> Self {
        load_program(&mut test.svm, ID, "squads_multisig.so");
        let (multisig, mut account) = fixture_account("squads_multisig");
        assert_eq!(account.owner, ID);
        let data = &mut account.data;
        // One approval is enough, and nothing delays an execution.
        assert_eq!(data[THRESHOLD_AT..THRESHOLD_AT + 2], 1_u16.to_le_bytes());
        assert_eq!(data[THRESHOLD_AT + 2..TRANSACTION_INDEX_AT], [0; 4]);

        // After the optional rent collector and the bump: the members.
        let members_at = RENT_COLLECTOR_AT
            + match data[RENT_COLLECTOR_AT] {
                0 => 1,
                _ => 33,
            }
            + 1;
        let count = u32::from_le_bytes(data[members_at..members_at + 4].try_into().unwrap());
        assert_eq!(count, 2, "the multisig has two members");
        assert_eq!(data.len(), members_at + 4 + 2 * MEMBER_LEN);
        let members = [Keypair::new(), Keypair::new()];
        // Squads keeps its members in the order of their keys.
        let mut keys = members.each_ref().map(Keypair::pubkey);
        keys.sort();
        for (index, key) in keys.iter().enumerate() {
            let at = members_at + 4 + index * MEMBER_LEN;
            assert_eq!(data[at + 32], ALL_PERMISSIONS);
            data[at..at + 32].copy_from_slice(key.as_ref());
        }
        test.svm.set_account(multisig, account).unwrap();
        // The vault holds nothing, so a member pays for what the vault's
        // transactions create.
        for member in &members {
            test.svm
                .airdrop(&member.pubkey(), LAMPORTS_PER_SOL)
                .unwrap();
        }

        let vault = address(&[SEED_PREFIX, multisig.as_ref(), SEED_VAULT, &[0]]);
        assert_eq!(test.lamports(&vault), 0);
        // The vault is the collection's root: its update authority.
        assert_eq!(core::collection(test).base.update_authority, vault);
        Self {
            address: vault,
            multisig,
            members,
        }
    }

    /// The member that proposes, approves, executes and pays.
    pub fn member(&self) -> &Keypair {
        &self.members[0]
    }

    /// One transaction that runs `instructions` as the vault: the member
    /// creates the vault transaction and its proposal, approves it and
    /// executes it. The member pays the rent of both accounts, and is the
    /// transaction's only signer.
    pub fn transaction(&self, test: &Test, instructions: &[Instruction]) -> Vec<Instruction> {
        let member = self.member().pubkey();
        // The multisig counts its transactions.
        let account = test.svm.get_account(&self.multisig).unwrap();
        let index = u64::from_le_bytes(
            account.data[TRANSACTION_INDEX_AT..TRANSACTION_INDEX_AT + 8]
                .try_into()
                .unwrap(),
        ) + 1;
        let transaction = address(&[
            SEED_PREFIX,
            self.multisig.as_ref(),
            SEED_TRANSACTION,
            &index.to_le_bytes(),
        ]);
        let proposal = address(&[
            SEED_PREFIX,
            self.multisig.as_ref(),
            SEED_TRANSACTION,
            &index.to_le_bytes(),
            SEED_PROPOSAL,
        ]);
        let (message, accounts) = compile(self.address, instructions);

        let create = instruction(
            VAULT_TRANSACTION_CREATE,
            // The vault's index, no ephemeral signers, the message, no memo.
            &(0_u8, 0_u8, message, None::<String>),
            vec![
                AccountMeta::new(self.multisig, false),
                AccountMeta::new(transaction, false),
                AccountMeta::new_readonly(member, true),
                AccountMeta::new(member, true),
                AccountMeta::new_readonly(system_program::ID, false),
            ],
        );
        let propose = instruction(
            PROPOSAL_CREATE,
            // Not a draft: open for votes at once.
            &(index, false),
            vec![
                AccountMeta::new_readonly(self.multisig, false),
                AccountMeta::new(proposal, false),
                AccountMeta::new_readonly(member, true),
                AccountMeta::new(member, true),
                AccountMeta::new_readonly(system_program::ID, false),
            ],
        );
        let approve = instruction(
            PROPOSAL_APPROVE,
            // No memo.
            &None::<String>,
            vec![
                AccountMeta::new_readonly(self.multisig, false),
                AccountMeta::new(member, true),
                AccountMeta::new(proposal, false),
            ],
        );
        // The executing member comes before the transaction's own accounts.
        let execute = Instruction::new_with_bytes(
            ID,
            &VAULT_TRANSACTION_EXECUTE,
            [
                vec![
                    AccountMeta::new_readonly(self.multisig, false),
                    AccountMeta::new(proposal, false),
                    AccountMeta::new_readonly(transaction, false),
                    AccountMeta::new_readonly(member, true),
                ],
                accounts,
            ]
            .concat(),
        );
        vec![create, propose, approve, execute]
    }

    /// Runs `instruction` as the vault, in one transaction that the member
    /// alone signs and pays for.
    pub fn run(&self, test: &mut Test, instruction: Instruction) -> Sent {
        self.try_run(test, instruction)
            .unwrap_or_else(|failed| panic!("{}\n{}", failed.err, failed.meta.pretty_logs()))
    }

    /// `run`, for a vault transaction that may fail.
    pub fn try_run(
        &self,
        test: &mut Test,
        instruction: Instruction,
    ) -> Result<Sent, Box<FailedTransactionMetadata>> {
        let instructions = self.transaction(test, &[instruction]);
        test.try_send_paid_by(self.member(), &instructions, &[])
    }

    /// Opens migrations, as the root does on mainnet: the vault adds the
    /// UpdateDelegate plugin to the collection, naming the program's delegate
    /// address as its one additional delegate. The plugin's own authority
    /// stays the root's. The member pays for the collection's growth.
    pub fn open_migrations(&self, test: &mut Test) -> Sent {
        let open = core::add_update_delegate(self.address, self.member().pubkey());
        self.run(test, open)
    }

    /// Closes migrations: the vault removes the plugin, and with it the
    /// delegate.
    pub fn close_migrations(&self, test: &mut Test) -> Sent {
        let close = core::remove_update_delegate(self.address, self.member().pubkey());
        self.run(test, close)
    }
}
