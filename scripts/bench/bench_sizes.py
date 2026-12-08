"""Output sizes for Stage 2 rows and the `--size` filter that narrows them.

Example:
    size_arguments(parser)
    args = parser.parse_args(["--size", WIDE])
    select_sizes(args.size)
    assert output_sizes() == (WIDE,)
"""

NARROW = "1920x1080"
WIDE = "5120x1440"
OUTPUT_SIZES = (NARROW, WIDE)
selected_sizes = set(OUTPUT_SIZES)


def size_arguments(parser):
    parser.add_argument(
        "--size",
        action="append",
        choices=OUTPUT_SIZES,
        help="repeatable output size filter; default runs every size",
    )


def select_sizes(sizes):
    """Keep only these output sizes in later `output_sizes` calls; empty keeps all."""
    selected_sizes.clear()
    selected_sizes.update(sizes or OUTPUT_SIZES)


def output_sizes(sizes=OUTPUT_SIZES):
    """Return the sizes kept by `select_sizes`, in their listed order."""
    return tuple(size for size in sizes if size in selected_sizes)
