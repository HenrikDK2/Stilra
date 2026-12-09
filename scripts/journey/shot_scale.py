"""Output scale argument for `just shot`."""

import argparse
from decimal import Decimal, InvalidOperation


def output_scale(value):
    try:
        scale = Decimal(value)

        if scale.is_finite() and Decimal("0.5") <= scale <= 4:
            units = scale * 120

            if abs(units - round(units)) < Decimal("0.000001"):
                return format(scale.normalize(), "f")
    except InvalidOperation:
        pass

    raise argparse.ArgumentTypeError("scale must be a multiple of 1/120 from 0.5 to 4")
