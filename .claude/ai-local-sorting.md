# ai-local-sorting

## Purpose
uses an ollama server on the home network to sort unfamiliar merchants, summarize the month and
turn questions into searches.

## Where it lives
- `src/ollama.rs`: the client, and the checks on address and model name
- `src/ai.rs`: the background worker, prompts, and checks on every answer
- `src/facts.rs`: the "worth knowing" facts, plain arithmetic with no ai
- `src/store.rs`: `guesses` and `recaps` tables, and where a guess enters the `ledger` view
- `tests/fake_ollama.py`, `tests/test_ai.py`: coverage, including a model that misbehaves

## Behavior
- a guess applies only where plaid had no category or low confidence, and you haven't decided
- keeping a guess turns it into a merchant rule. your choices are sent along as examples
- the summary shows only while its facts still match, otherwise the plain facts show alone
- a question becomes a search, and the page shows how it was read next to the answer
- when ollama is down it retries every 10 minutes and nothing else is affected

## Constraints & decisions
- the model never supplies a number. a headline with any digit in it is dropped
- it can't choose any kind of transfer (the `transfers` group included) or income, so a guess never changes a total
- it can use categories you added, but never `other.general`, or it would file what it doesn't know
  there instead of saying so
- merchant names are untrusted text: answers are limited to known categories and ids
- addresses off the home network and ollama cloud models are refused at startup
- the database is never locked while the model is thinking

_Updated: 2026-12-26_
