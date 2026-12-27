// runs the bank sign-in. this page alone may load plaid's script.

const status = document.getElementById("status");
const query = new URLSearchParams(location.search);

/** shows what is happening, or what went wrong. */
function say(text) {
  status.textContent = text;
}

/** asks our own server, throwing its message when it refuses. */
async function ask(path, body) {
  const options = body && {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  };
  const response = await fetch(path, options);
  const answer = await response.json();
  if (response.status === 401) throw new Error("You've been signed out. Go back to accounts to sign in, then start again.");
  if (!response.ok) throw new Error(answer.error);
  return answer;
}

/** hands the finished sign-in to the server, which stores it encrypted. */
async function finish(publicToken, details) {
  say("Saving the connection…");
  try {
    await ask("/api/link/finish", {
      public_token: publicToken,
      institution_id: details.institution?.institution_id ?? "",
      name: details.institution?.name ?? "Bank",
      masks: details.accounts.map((account) => account.mask).filter(Boolean),
    });
    location.assign("/#accounts");
  } catch (error) {
    say(error.message);
  }
}

/** opens the sign-in, resuming it if the bank just sent us back here. */
async function start() {
  const returning = query.has("oauth_state_id");
  const { token } = returning
    ? await ask("/api/link/pending")
    : await ask("/api/link/token", { bank: query.get("bank") ?? "", only: query.get("only") ?? "" });
  if (!window.Plaid) {
    say("Plaid's sign-in didn't load. Check that your ad blocker or DNS allows cdn.plaid.com.");
    return;
  }
  window.Plaid.create({
    token,
    receivedRedirectUri: returning ? location.href : undefined,
    onSuccess: finish,
    onExit: (error) => say(error?.display_message ?? error?.error_message ?? "Nothing was connected."),
  }).open();
}

start().catch((error) => say(error.message));
