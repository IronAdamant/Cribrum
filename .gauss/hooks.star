# Each check runs on every merge candidate for main. The policy on main
# requires all four.

def check_hook(name):
    hook(
        name = name,
        check = name,
        events = ["merge.candidate_updated"],
        channels = ["main"],
        action = piston(config = "piston.star", targets = [name]),
    )

check_hook("fmt")
check_hook("clippy")
check_hook("test")
check_hook("build")
