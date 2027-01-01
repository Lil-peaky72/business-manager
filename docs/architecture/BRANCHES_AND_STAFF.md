# Owner, branches and employees

```text
Owner ── sees and controls everything
 ├─ Employees of the main shop
 ├─ Branch A ── its manager ── its employees
 └─ Branch B ── its manager ── its employees
```

Branches are optional. A business with one shop has an owner and employees, and needs nothing from this page.

| Who | Adds | Sees | Signs in on |
|---|---|---|---|
| Owner | Branches, managers, all employees, roles | Everything, and **Reports, All branches** | The first computer, and at a branch after **Sign in there** |
| Branch manager | Employees of that branch | That branch | The phone or computer of the branch |
| Employee | Nobody | What their roles allow, in their branch | The phone or computer of their branch |

## Adding a branch

1. **Business Settings, Branches, Add a branch** on the first computer. The owner writes the name of the branch and of its manager. This makes the branch, its first location, the employee, the sign-in with the role *Branch Manager*, and an invitation.
2. The owner sends the whole message to the manager. It holds the download link, the address of the [central service](SYNC_CONTRACT.md), a code and the username. It works once, for one day.
3. On the new phone or computer the manager chooses **Join my business**, pastes the message and chooses a password.

The manager is then **in charge** of that device (`app_meta`, key `device.in_charge`): its backups, its recovery code, its licence and conflicts, and approving their own entries, because nobody is above them there. Downloading all information stays with the owner.

## Giving an employee a sign-in

- **On the device they work on:** the manager, or the owner in the main shop, types a temporary password. The employee replaces it at the first sign-in.
- **From the main shop, for someone in a branch:** the owner gets an invitation instead. The employee opens **I have an invitation** on the sign-in page of the branch. The same helps a manager who forgot the password.

## Passwords

A password belongs to one device. Its hash never leaves it, and no one is asked for the password of someone else. An account arrives at the other branches without a password, so nobody can sign in there without an invitation.

## What a branch manager cannot do

Choose or change managers, give roles outside the branch, change people of another branch, change what a role allows, add branches, or see the figures of other branches. The Rust services check this, not the screens.

## Notice board

The dashboard shows notices. The owner writes to the whole business, a branch or an employee; whoever holds `notice.post` in a branch writes to that branch and its employees. Everyone reads only what is meant for them. The writer and the owner can take a notice down. Notices travel like other shared records, so the database of every branch holds them; the program shows each only to those it is for.
