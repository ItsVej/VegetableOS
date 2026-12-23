# When the hub is down

Workspaces on other machines keep running, but models, Canopy and approvals go
through the hub.

- **It hung or crashed.** It restarts itself, usually within two minutes. You do
  not need to do anything.
- **It is still silent after five minutes.** Every machine that can reach the
  internet, the hub's own included, sends "Your hub is not answering" to your
  phone. Check the hub's power and network cable. If both are fine, turn it off
  and on. If Canopy still opens, the hub works and another machine has lost its
  connection to it.
- **It answers again.** You get "Your hub is back".

You only get these messages on devices where you turned on notifications in
Canopy. A second machine covers a hub that loses power. Nothing can reach your
phone while the internet connection they share is down; the message follows when
it returns, if the hub is still silent.

The hub prepares the messages in advance, encrypted for your device, and they
expire within a day. The machines holding them never receive a notification key.
Until then, a compromised machine could repeat them or send your device a message
it cannot read, which shows as "Fleet needs attention".
