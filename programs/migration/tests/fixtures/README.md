# Fixtures

Mainnet programs the LiteSVM tests load, and mainnet accounts they run against, written by `scripts/dump-fixtures.sh`. Don't edit by hand.

The programs are other projects', and the repository doesn't commit them: `scripts/fetch-programs.sh` dumps each from mainnet into this directory, and keeps it only if it is the build that `programs.json` pins by its SHA-256.

| File | Program | Last deployed slot | Upgradeable | Source | License |
| --- | --- | --- | --- | --- | --- |
| `mpl_token_metadata.so` | `metaqbxxUerdq28cj1RbAWkYQm3ybzjb6a8bt518x1s` | 380725176 | no | [metaplex-foundation/mpl-token-metadata](https://github.com/metaplex-foundation/mpl-token-metadata) | Metaplex NFT Open Source License 1.0 |
| `mpl_core.so` | `CoREENxT6tW1HoK8ypY1SxRMZTcVPm7R94rH4PZNhX7d` | 455005931 | yes | [metaplex-foundation/mpl-core](https://github.com/metaplex-foundation/mpl-core) | Metaplex NFT Open Source License 1.0 |
| `squads_multisig.so` | `SQDS4ep65T869zMMBKyuUq6aD6EgTu8psMjkvj52pCf` | 302582236 | no | [Squads-Protocol/v4](https://github.com/Squads-Protocol/v4) | AGPL-3.0 |

Accounts, in the `solana account --output json` format, read at slot 487204031:

| File | Account | Is |
| --- | --- | --- |
| `piggy_gang_collection.json` | `J3nHgSDJj6CPj2ypuDWNuvuiYii965RcSmFAPQVDWA18` | Piggy Gang's Core collection, as mpl-core holds it |
| `squads_multisig.json` | `CVv4QLkPyz79S41BAH16dBEjHuivLQZDJwMc5mLZHQGN` | The Squads multisig whose first vault is the collection's root |
| `sol_gang_1_mint.json` | `4rrfNiudjPsG8nyQxnG9z5V7dxJ3L9Xw6s3YVhg2bSLK` | The mint of Piggy SOL Gang #1 |
| `sol_gang_1_metadata.json` | `9zNZCtWSuSeDgNN7gGdqaNzrgttLsZpUcHfgnLsMZL9T` | Its metadata, as Token Metadata holds it |
| `sol_gang_1_edition.json` | `7Jyty2KJ5fmAiiFKRhXEHPjbKPgVZAd8pVSJd6DsM1Cr` | Its master edition |
| `sol_gang_3_mint.json` | `2iqkp5GhCPi7Sv75SW12PYy234R53FTe6NaEx7Uusq1k` | The mint of Piggy SOL Gang #3 |
| `sol_gang_3_metadata.json` | `AYYbkvvrx3gzWvCUGM3Dus4Q3goSUdQVjYybu5qPoTcF` | Its metadata, as Token Metadata holds it |
| `sol_gang_3_edition.json` | `C6GwkwhmHbN7YbmKwVg5vh8X8Dm8WQSn4Q76qG8CYc4b` | Its master edition |
| `sol_gang_195_mint.json` | `6wHFk4Z8NXrJGBrvdvd3yJHkPoYq6NEeCqPA3Sh2mxmA` | The mint of Piggy SOL Gang #195, which has no token standard |
| `sol_gang_195_metadata.json` | `Aomri16DS4Q69bkQ5hbwB5TUdA8tiF4NN8zXvbqoWeku` | Its metadata, as Token Metadata holds it |
| `sol_gang_195_edition.json` | `3eCBfi6yc3R6kstfbjpJqLnvRfvfpM9M8ePuSoXQiJsi` | Its master edition |
| `sol_gang_804_mint.json` | `4oU7CaHfLCkxENicTLLXW91HxaszhK8369MrP4puQtgV` | The mint of Piggy SOL Gang #804, which has no new art |
| `sol_gang_804_metadata.json` | `AorYUGKJTXddt7qrT3hAAsyJGJgMy9ANCNytusBuvXW9` | Its metadata, as Token Metadata holds it |
| `sol_gang_804_edition.json` | `CitRXWS3XCP7nioCeqd5iwQrUx9bTvS1akuQ8xP9A9H4` | Its master edition |
| `girl_gang_1310_mint.json` | `Dk1cJAAYPMa6Y39Qs31Jo8EofTJqJFFE62FXDdtyRQmN` | The mint of Piggy Girl Gang #1310 |
| `girl_gang_1310_metadata.json` | `EeXZ1TeLuBTfDh3VA1uMx1b7WD13984Pf28xQ7fZE3gM` | Its metadata, as Token Metadata holds it |
| none | `68eK8qEqM3Y2MvYT8wz8RDPPBrGSvZiFhEswLX83jhcv` | Its master edition's address, where mainnet has no account |
| `pig_mud_2_mint.json` | `HM1MP6f13C5NjZHV6WBGgXXPnP9jbu6DyPpKVpCxGuiz` | The mint of Pig Mud #2 |
| `pig_mud_2_metadata.json` | `jBYx2wbFaY6Ko7TdDGMTNFp2DNwsbNwejSwqrjUQr8m` | Its metadata, as Token Metadata holds it |
| `pig_mud_2_edition.json` | `FDccJeREpT5MWwBqVVEFAHsqVLTQdgLrzYZxLCKcJFzP` | Its master edition |
