# token

`token_extractor.py` — log in to the Xiaomi cloud and print every device on the
account along with its **miio token**, local IP, MAC, model, and (for BLE
devices) beacon key. The token is what the cloud-token control path needs — e.g.
Home Assistant's `xiaomi_miio`, or seeding a fresh token before rooting. It is
**not** needed for Valenada's local loopback daemon, which talks to the robot
directly.

This is Piotr Machowski's [Xiaomi Cloud Tokens Extractor](https://github.com/PiotrMachowski/Xiaomi-cloud-tokens-extractor).

## Setup

```sh
pip install -r requirements.txt
```

## Use

Interactive (prompts for login method, credentials, and server):

```sh
python token_extractor.py
```

It asks for **password** (`p`) or **QR code** (`q`) login, handles captcha and
email 2FA, then lists devices per server. Leave the server blank to scan all
regions (`cn de us ru tw sg in i2`); pick the one your account is on to go
faster.

Non-interactive (password login only, no captcha/2FA):

```sh
python token_extractor.py -ni -u <username> -p <password> [-s <server>] [-o tokens.json]
```

Flags: `-ni`/`--non_interactive`, `-u`/`--username`, `-p`/`--password`,
`-s`/`--server`, `-o`/`--output` (write results as JSON), `-l`/`--log_level`
(`DEBUG` to trace the login flow), `--host` (address shown for the
captcha/QR image server, which listens on port 31415).

The output contains live device tokens — treat it as a secret and don't commit it.
