# Development tasks.
default:
    @just --list

#[ Application ]

# Fast type-check core, services, and UI crates without full binary linking.
check-fast:
    cargo check -p deskmat-core -p deskmat-services -p deskmat-ui

# Type-check the entire workspace.
check:
    cargo check --workspace

# Run fast unit tests in core, services, and UI crates.
test-fast:
    cargo test -p deskmat-core -p deskmat-services -p deskmat-ui

# Run unit and integration tests across the workspace.
test:
    cargo test --workspace

#[ Documentation ]

# Generate and update all derived documentation across the workspace.
docs:
    tomet-convert .
    tomet format -i .

# Check that all documents match export targets and format cleanly.
docs-check:
    tomet format --check .
    tomet-convert --check .
