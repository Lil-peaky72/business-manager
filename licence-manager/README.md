# Licence Manager

Your own program for approving customers of Business Manager. It holds the key that signs licences, so **never give it to a customer**.

Contract: [`docs/architecture/LICENSING_CONTRACT.md`](../docs/architecture/LICENSING_CONTRACT.md).

## First time

1. Get the installer from the GitHub check named *desktop* (artifact `licence-manager-windows-installer-unsigned`), or build it with `npm run licences:desktop`.
2. Open it. Your email is the username; choose a password. Write the recovery code on paper.
3. **Settings:** set your contact, the trial days, and how approvals travel.
4. Copy **Text to build into Business Manager** into `src-tauri/resources/trust/licence-keys.json`, then build the version you give to customers. From then on it asks for licences.
5. **Save a copy** to a USB drive. Repeat after you approve customers.

## Sending approvals through GitHub (free)

1. On GitHub, create a new **public** repository only for this, for example `licences`, with a README so the branch exists.
2. Settings, Developer settings, Fine-grained tokens: allow **only that repository**, with *Contents: Read and write*.
3. In the Licence Manager's Settings choose *Through GitHub*, and enter `owner/licences`, the branch and the token. The token is stored encrypted.

Set this up before step 4 above, because the address is built into the customers' program.

## Every day

| You want to | Do this |
|---|---|
| Approve a new customer | **Approve a request**, paste the text they sent, choose how long, Approve |
| Renew | Open the customer, **Renew or change** |
| Stop someone who has not paid | **Pause**, with a message they will see. **Resume** when they pay |
| Customer replaced or added a computer | Ask for the request made on it, then **Add computer** |
| Reach a customer who stays offline | When approving, or under **Renew or change**, choose **Must go online**: at least every 30 days, for example. Leave it at *Never needed* for a customer without internet |
| End it for good | **Withdraw** |

If *Online* says *Waiting*, open the customer and press **Send online again**, or send the text by hand.

## Development

`npm run licences:dev`, `npm run licences:build`, and `cargo test --manifest-path licence-manager/src-tauri/Cargo.toml`.
