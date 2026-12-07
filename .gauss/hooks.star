# The test task runs on every merge candidate for main, and main's policy
# requires it.

hook(
    name = "test",
    check = "test",
    events = ["merge.candidate_updated"],
    channels = ["main"],
    action = piston(config = "piston.star", targets = ["test"]),
)
