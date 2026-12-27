# ai-local-sorting

## Purpose
uses an ollama server on the home network to sort unfamiliar merchants, summarize the month and
turn questions into searches.

## Where it lives
- `src/ollama.rs`: the client, and the checks on address and model name
- `src/ai.rs`: the background worker, prompts, and checks on every answer
- `src/sync.rs`: `App` holds the model in use, and `knock` remembers for 20 seconds if its server is up
- `web/app.js`: `ai` is its page, `aiForm` the connection in settings, `findAi` shows or hides the tab
- `src/facts.rs`: the "worth knowing" facts, plain arithmetic with no ai
- `src/store.rs`: `guesses` and `recaps` tables, and where a guess enters the `ledger` view
- `tests/fake_ollama.py`, `tests/test_ai.py`: coverage, including a model that misbehaves

## Behavior
- a guess applies only where plaid had no category or low confidence, and you haven't decided
- keeping a guess turns it into a merchant rule. your choices are sent along as examples
- the summary shows only while its facts still match, otherwise the plain facts show alone
- a question becomes a search, and the page shows how it was read next to the answer
- the settings page connects a server without a restart. its choice is kept in `meta` as `ollama` and beats
  `.env`. choosing what `.env` says removes it, so `.env` counts again. an empty address means turned off
- the tab shows only while the server answers `/api/tags`. a page never waits for that check, because a machine
  that is off takes three seconds to give up on
- a server that doesn't answer is saved anyway, since it may be asleep
- when ollama is down it retries every 10 minutes and nothing else is affected. a page that finds it back up
  ends that wait

## Constraints & decisions
- the model never supplies a number. a headline with any digit in it is dropped
- it can't choose any kind of transfer (the `transfers` group included) or income, so a guess never changes a total
- it can use categories you added, but never `other.general`, or it would file what it doesn't know
  there instead of saying so
- merchant names are untrusted text: answers are limited to known categories and ids
- addresses off the home network and ollama cloud models are refused, at startup and on the settings page. a bare
  number is refused too, because curl reads it as an address that could be anywhere
- the address and model allow few characters, because the address goes into curl's settings and a line break
  there would add a setting
- the database is never locked while the model is thinking

_Updated: 2026-12-26_
