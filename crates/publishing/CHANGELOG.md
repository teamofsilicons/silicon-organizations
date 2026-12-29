# Changelog

## 0.1.2

Existing code needs no change.

- All calls to Organizations share one HTTP client, so they reuse open connections. No answer is kept.

## 0.1.1

Additions only. Existing code needs no change.

- `lookup_publisher` and `Publisher` look up the organization a resource can be published under.
- `Context::default_publisher` picks the publisher for an account.
- `Context::can_answer`, `invitation_targets` and `author_allows` answer what an organization may do as a co-author.
- `valid_organization_id` checks the form of an organization ID.

## 0.1.0

First release.
