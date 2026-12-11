#!/usr/bin/env python3
"""An independent closed-form oracle for vinex's built-ins (plans/m3b-builtins.md §1.6).

Written from Excel's published formulas and SPEC.md, never from vinex's source:
it recomputes the `# ref closed-form` references of `tests/builtins/*.vx`, so a
value copied from vinex's output, or a period rule vinex and the stated value
share, is caught.

    python3 -I scripts/oracle.py '<expr>'
    python3 -I scripts/oracle.py --check <file-or-dir>...

Standard library only; exact arithmetic with `fractions.Fraction`. Text is a
Python `str`, indexed by code point as SPEC §13.3 counts characters.
"""

import datetime
import math
import re
import sys
import unicodedata
from decimal import Decimal, localcontext
from fractions import Fraction


class Unsupported(Exception):
    """An expression outside the oracle's subset."""


class VxError(Exception):
    """A vinex error the oracle derives (`!code`)."""

    def __init__(self, code, why=""):
        super().__init__(why)
        self.code = code


# ---------------------------------------------------------------------------
# Values: a number with a unit, {name: exponent}; {} is a plain number.


class Q:
    def __init__(self, v, unit=None):
        self.v = Fraction(v)
        self.unit = {k: e for k, e in (unit or {}).items() if e != 0}

    def plain(self):
        return not self.unit

    def time(self):
        """(time unit, exponent), or None: at most one time unit is read."""
        times = [(k, e) for k, e in self.unit.items() if k in DAYS]
        if len(times) > 1:
            raise Unsupported("two time units")
        return times[0] if times else None

    def money(self):
        """The unit without its time part."""
        return {k: e for k, e in self.unit.items() if k not in DAYS}


# SPEC §8.3: a year is 365.2425 days, a month a twelfth of it, a week 7 days.
DAYS = {
    "year": Fraction("365.2425"),
    "month": Fraction("365.2425") / 12,
    "week": Fraction(7),
    "day": Fraction(1),
}
# Units the oracle reads besides time and currency codes (`USD`): opaque,
# never converted.
OTHER_UNITS = {"kg", "g", "km", "m"}
PLURALS = {"years": "year", "months": "month", "weeks": "week", "days": "day"}


def time_unit(name):
    """The time unit `name` (singular or plural), or None."""
    name = PLURALS.get(name, name)
    return name if name in DAYS else None


# ---------------------------------------------------------------------------
# Parsing: the subset of vinex expressions the oracle reads.


DATE = re.compile(r"(\d{4})-(\d{2})-(\d{2})(?![\d.])")
ESCAPES = {"n": "\n", "t": "\t", '"': '"', "\\": "\\"}


def string_token(text, i):
    """The text literal starting at `text[i]` (a `"`) and the index after it."""
    out = []
    j = i + 1
    while j < len(text):
        c = text[j]
        if c == '"':
            return "".join(out), j + 1
        if c == "\\":
            if j + 1 >= len(text) or text[j + 1] not in ESCAPES:
                raise Unsupported("an escape other than \\n \\t \\\" \\\\")
            out.append(ESCAPES[text[j + 1]])
            j += 2
        else:
            out.append(c)
            j += 1
    raise Unsupported("an unterminated text")


def tokens(text):
    out = []
    i = 0
    while i < len(text):
        c = text[i]
        date = DATE.match(text, i)
        if c.isspace():
            i += 1
        elif c == '"':
            value, i = string_token(text, i)
            out.append(("str", value))
        elif date:
            try:
                out.append(("date", datetime.date(*(int(g) for g in date.groups()))))
            except ValueError:
                raise Unsupported(f"the date `{date.group(0)}`")
            i = date.end()
        elif c.isdigit() or (c == "." and i + 1 < len(text) and text[i + 1].isdigit()):
            j = i
            while j < len(text) and (text[j].isdigit() or text[j] in "._"):
                j += 1
            raw = text[i:j].replace("_", "")
            if raw.count(".") > 1:
                raise Unsupported(f"bad number `{text[i:j]}`")
            if j < len(text) and text[j].isalpha():
                raise Unsupported(f"`{text[i:j + 1]}…`: a number with a letter glued to it")
            out.append(("num", Fraction(raw)))
            i = j
        elif c.isalpha():
            j = i
            while j < len(text) and (text[j].isalnum() or text[j] == "_"):
                j += 1
            out.append(("id", text[i:j]))
            i = j
        elif text.startswith(("==", "!=", "<=", ">="), i):
            out.append(("cmp", text[i : i + 2]))
            i += 2
        elif c in "<>":
            out.append(("cmp", c))
            i += 1
        elif c in "+-*/(),%^[]&":
            out.append((c, c))
            i += 1
        else:
            raise Unsupported(f"unexpected `{c}`")
    out.append(("end", None))
    return out


class Parser:
    def __init__(self, text, declared=()):
        self.toks = tokens(text)
        self.i = 0
        # Base units the file declares (`unit seat`): opaque, like kg.
        self.declared = set(declared)

    def peek(self, k=0):
        return self.toks[min(self.i + k, len(self.toks) - 1)]

    def take(self, kind=None):
        t = self.peek()
        if kind is not None and t[0] != kind:
            raise Unsupported(f"expected `{kind}`, found `{t[1]}`")
        self.i += 1
        return t

    def parse(self):
        e = self.expr()
        if self.peek()[0] != "end":
            raise Unsupported(f"unexpected `{self.peek()[1]}`")
        return e

    def expr(self):
        e = self.comparison()
        if self.peek() == ("id", "to"):
            # `<rate> to %/P`
            self.take()
            self.take("%")
            self.take("/")
            period = time_unit(self.take("id")[1])
            if period is None:
                raise Unsupported("`to %/P` needs a time unit")
            e = ("to_rate", e, period)
        return e

    def comparison(self):
        e = self.joined()
        if self.peek()[0] == "cmp":
            op = self.take()[1]
            e = ("cmp", op, e, self.joined())
        return e

    def joined(self):
        """`&` binds looser than arithmetic, tighter than comparisons (§7.1)."""
        e = self.additive()
        while self.peek()[0] == "&":
            self.take()
            e = ("cat", e, self.additive())
        return e

    def additive(self):
        e = self.term()
        while self.peek()[0] in "+-":
            op = self.take()[0]
            e = ("bin", op, e, self.term())
        return e

    def term(self):
        e = self.unary()
        while self.peek()[0] in "*/":
            op = self.take()[0]
            e = ("bin", op, e, self.unary())
        return e

    def unary(self):
        if self.peek()[0] == "-":
            self.take()
            return ("neg", self.unary())
        return self.primary()

    def primary(self):
        t = self.peek()
        if t[0] == "(":
            self.take()
            e = self.expr()
            self.take(")")
            return e
        if t[0] == "id" and self.peek(1)[0] == "(":
            name = self.take()[1]
            self.take("(")
            args = []
            if self.peek()[0] != ")":
                args.append(self.expr())
                while self.peek()[0] == ",":
                    self.take()
                    args.append(self.expr())
            self.take(")")
            return ("call", name, args)
        if t[0] == "num":
            return ("lit", self.quantity(self.take()[1]))
        if t[0] in ("str", "date"):
            return ("lit", self.take()[1])
        if t[0] == "[":
            self.take()
            items = []
            if self.peek()[0] != "]":
                items.append(self.expr())
                while self.peek()[0] == ",":
                    self.take()
                    items.append(self.expr())
            self.take("]")
            return ("list", items)
        if t[0] == "id" and t[1] in ("true", "false"):
            return ("lit", self.take()[1] == "true")
        if EXCEL is not None and t[0] == "id" and t[1].lower() in ("true", "false"):
            return ("lit", self.take()[1].lower() == "true")
        if EXCEL is not None and t[0] == "id" and CELL.fullmatch(t[1]):
            return ("cell", self.take()[1])
        raise Unsupported(f"unexpected `{t[1]}`")

    def quantity(self, v):
        """A number literal and what follows it: `6%`, `6%/year`, `10 years`,
        `100 USD`, `100 USD/month`, `100 USD/seat`, `100 USD/month^2`,
        `100 month^-1`."""
        unit = {}
        if self.peek()[0] == "%":
            self.take()
            v = v / 100
        elif self.peek()[0] == "id" and self.peek(1)[0] != "(" and self.peek()[1] != "to":
            name, e = self.unit_name()
            unit[name] = e
        else:
            return Q(v)
        if self.peek()[0] == "/" and self.peek(1)[0] == "id":
            self.take()
            per, e = self.unit_name()
            if per in unit or (per in DAYS and any(k in DAYS for k in unit)):
                raise Unsupported("a unit per a unit of the same kind")
            unit[per] = -e
        return Q(v, unit)

    def unit_name(self):
        """A unit and its exponent (`month`, `month^-2`)."""
        name = self.take("id")[1]
        name = time_unit(name) or name
        known = name in DAYS or name in OTHER_UNITS or name in self.declared
        if not (known or is_currency({name: 1})):
            raise Unsupported(f"the unit `{name}`")
        e = 1
        if self.peek()[0] == "^":
            self.take()
            sign = 1
            if self.peek()[0] == "-":
                self.take()
                sign = -1
            x = self.take("num")[1]
            if x.denominator != 1 or x == 0:
                raise Unsupported("an exponent that isn't a whole number")
            e = sign * int(x)
        return name, e


# ---------------------------------------------------------------------------
# Evaluation.


def evaluate(e):
    kind = e[0]
    if kind == "lit":
        return e[1]
    if kind == "cell":
        return read_cell(e[1])
    if EXCEL is not None and kind in ("bin", "neg", "cmp"):
        return excel_operator(e)
    if kind == "cat":
        if EXCEL is None:
            raise Unsupported("`&` outside Excel mode (display text)")
        return excel_text(evaluate(e[1])) + excel_text(evaluate(e[2]))
    if kind == "list":
        # §12.2: an error inside a list is a value there, each function's to
        # handle; the list itself is not an error.
        return [held(x) for x in e[1]]
    if kind == "cmp":
        return compare_values(e[1], evaluate(e[2]), evaluate(e[3]))
    if kind == "neg":
        x = number(evaluate(e[1]))
        return Q(-x.v, x.unit)
    if kind == "bin":
        return arithmetic(e[1], number(evaluate(e[2])), number(evaluate(e[3])))
    if kind == "to_rate":
        x = number(evaluate(e[1]))
        t = x.time()
        if x.money() or t is None or t[1] != -1:
            raise VxError("unit-mismatch", "`to %/P` needs a percent per time")
        # Division by the period ratio: 6%/year to %/month is 0.5%/month.
        return Q(x.v * DAYS[e[2]] / DAYS[t[0]], {e[2]: -1})
    if kind == "call":
        name = e[1].upper()
        if name not in FUNCTIONS:
            raise Unsupported(f"the function `{e[1]}`")
        lo, hi = ARITY[name]
        if len(e[2]) < lo or (hi is not None and len(e[2]) > hi):
            raise VxError("arg", f"{name} takes {lo} to {hi} arguments")
        if name in LAZY_FUNCTIONS:
            return LAZY_FUNCTIONS[name](e[2])
        args = [evaluate(a) for a in e[2]]
        if EXCEL is not None and name == "NPV":
            # Microsoft's NPV page: empty cells, logical values and text
            # are ignored; only numbers are cash flows.
            args = args[:1] + [a for a in args[1:] if not isinstance(a, (Blank, bool, str))]
        if EXCEL is not None:
            args = [excel_arg(name, i, a) for i, a in enumerate(args)]
        if name not in TEXT_FUNCTIONS and name not in RAW_FUNCTIONS:
            args = [number(a) for a in args]
        return FUNCTIONS[name](args)
    raise Unsupported(kind)


def arithmetic(op, a, b):
    if not (a.plain() and b.plain()):
        raise Unsupported("arithmetic on quantities")
    if op == "+":
        return Q(a.v + b.v)
    if op == "-":
        return Q(a.v - b.v)
    if op == "*":
        return Q(a.v * b.v)
    if b.v == 0:
        raise VxError("div-zero", "division by zero")
    return Q(a.v / b.v)


def number(x):
    """`x`, a number: the oracle computes no other value's arithmetic."""
    if not isinstance(x, Q):
        raise Unsupported(f"arithmetic on {type(x).__name__}")
    return x


# (1 + r)^n is built exactly; past this its digits take too long.
MAX_PERIODS = 100_000


def power(base, n):
    """(base)^n for a whole n."""
    if n.denominator != 1:
        raise Unsupported("a non-whole number of periods")
    if abs(n) > MAX_PERIODS:
        raise Unsupported(f"more than {MAX_PERIODS} periods")
    if base == 0 and n < 0:
        raise VxError("div-zero", "a rate of -100% to a negative power")
    return base ** int(n)


def rate_arg(x):
    """SPEC §13.2: a plain rate per period, or a percent per time. Returns
    (rate, period or None)."""
    if x.plain():
        return x.v, None
    t = x.time()
    if x.money() or t is None or t[1] != -1:
        raise VxError("arg", "a rate is a plain number or a percent per time")
    return x.v, t[0]


def periods_arg(x, period):
    """A count of periods, or a time converted to the rate's period."""
    if x.plain():
        return x.v
    t = x.time()
    if x.money() or t is None or t[1] != 1:
        raise VxError("arg", "the number of periods is a count or a time")
    if period is None:
        raise VxError("arg", "a time period count needs a rate with a period")
    return x.v * DAYS[t[0]] / DAYS[period]


def timing_arg(args, i):
    if len(args) <= i:
        return Fraction(0)
    x = args[i]
    if not x.plain() or x.v not in (0, 1):
        raise VxError("arg", "the payment timing must be 0 or 1")
    return x.v


class Money:
    """The amounts of one call: one unit, a plain 0 going with any."""

    def __init__(self):
        self.unit = None

    def take(self, x):
        """`x`'s number, after checking its unit (time part removed) agrees
        with the call's."""
        unit = x.money()
        if not unit and x.v == 0:
            return x.v
        if self.unit is None:
            self.unit = unit
        elif self.unit != unit:
            # A plain non-zero beside a quantity, or two currencies (they
            # never convert, SPEC §8.5), is a mismatch. Other compatible
            # units convert to the first given (km and m): not the oracle's.
            if self.unit and unit and not (is_currency(self.unit) and is_currency(unit)):
                raise Unsupported("amounts in two units other than currencies")
            raise VxError("unit-mismatch", "the amounts of one call have one unit")
        return x.v


def is_currency(unit):
    """A single currency code: `USD`."""
    if len(unit) != 1:
        return False
    [(name, e)] = unit.items()
    return e == 1 and len(name) == 3 and name.isascii() and name.isupper()


def amount(x, money):
    """An amount: no time in its unit."""
    if x.time() is not None:
        raise VxError("arg", "an amount has no period")
    return money.take(x)


def per_period(x, period, typ, money, longer=None):
    """A payment (or NPV value) per the rate's period: an amount as is; a
    value per a shorter time Q is summed over the period (converting its
    unit), and earns from the period's end. A value per a longer time is
    `longer` (raised) for NPV."""
    value, k = payment(x, period, typ, money, None)
    if k != 1:
        raise longer
    return value


def payment(x, period, typ, money, n):
    """SPEC §13.2, a payment per time Q with the rate's period P. Returns the
    payment and k, the rate's periods per payment: Q no longer than P is
    converted to P (k = 1); Q longer than P is one payment every k = Q/P
    periods, k and N = n/k whole."""
    t = x.time()
    if t is None:
        return money.take(x), Fraction(1)
    if t[1] != -1:
        raise VxError("arg", "a payment is an amount or an amount per time")
    if period is None:
        raise VxError("arg", "a payment per time needs a rate with a period")
    ratio = DAYS[t[0]] / DAYS[period]
    if ratio > 1:
        if n is None:
            return money.take(x), ratio
        if ratio.denominator != 1:
            raise VxError("arg", f"a {t[0]} is not a whole number of {period}s")
        if (n / ratio).denominator != 1:
            raise VxError("arg", f"{n} periods are not a whole number of payments")
        return money.take(x), ratio
    if ratio < 1 and typ == 1:
        raise VxError("arg", "payments at the start of a shorter period need its rate")
    return money.take(x) / ratio, Fraction(1)


def annuity(pmt, k, r, n, typ, q):
    """The payments' part of Excel's FV: pmt·(1 + R·type)·((1+r)^n − 1)/R at
    the rate per payment period R = (1+r)^k − 1; each payment added, N of
    them, when R = 0."""
    big_r = power(1 + r, k) - 1
    if big_r == 0:
        return pmt * (n / k)
    return pmt * (1 + big_r * typ) * (q - 1) / big_r


def fv(args):
    """Excel: FV = -(pv·(1+r)^n + pmt·(1+r·type)·((1+r)^n − 1)/r);
    r = 0: -(pv + pmt·n). With k periods per payment, R for r and N for n
    (SPEC §13.2)."""
    r, period = rate_arg(args[0])
    n = periods_arg(args[1], period)
    typ = timing_arg(args, 4)
    money = Money()
    pmt, k = payment(args[2], period, typ, money, n)
    pv = amount(args[3], money) if len(args) > 3 else Fraction(0)
    q = power(1 + r, n)
    v = -(pv * q + annuity(pmt, k, r, n, typ, q))
    return Q(v, money.unit)


def pv(args):
    """Excel: PV = -(fv + pmt·(1+r·type)·((1+r)^n − 1)/r) / (1+r)^n;
    r = 0: -(fv + pmt·n). With k periods per payment, R for r and N for n
    (SPEC §13.2)."""
    r, period = rate_arg(args[0])
    n = periods_arg(args[1], period)
    typ = timing_arg(args, 4)
    money = Money()
    pmt, k = payment(args[2], period, typ, money, n)
    fv_ = amount(args[3], money) if len(args) > 3 else Fraction(0)
    q = power(1 + r, n)
    if q == 0:
        raise VxError("div-zero", "PV with a rate of -100%")
    v = -(fv_ + annuity(pmt, k, r, n, typ, q)) / q
    return Q(v, money.unit)


def pmt(args):
    """Excel: PMT = -(pv·(1+r)^n + fv)·r / ((1+r·type)·((1+r)^n − 1));
    r = 0: -(pv + fv)/n. The result is per the rate's period."""
    r, period = rate_arg(args[0])
    n = periods_arg(args[1], period)
    typ = timing_arg(args, 4)
    money = Money()
    pv_ = amount(args[2], money)
    fv_ = amount(args[3], money) if len(args) > 3 else Fraction(0)
    if n == 0:
        raise VxError("domain", "PMT needs a non-zero number of periods")
    timing = 1 + r * typ
    if timing == 0:
        raise VxError("div-zero", "1 + rate × type = 0")
    q = power(1 + r, n)
    if r == 0:
        v = -(pv_ + fv_) / n
    elif q == 1:
        raise VxError("div-zero", "(1 + rate)^periods = 1")
    else:
        v = -(pv_ * q + fv_) * r / (timing * (q - 1))
    unit = dict(money.unit or {})
    if period is not None:
        unit[period] = -1
    return Q(v, unit)


def npv(args):
    """Excel: NPV = Σ vi / (1+r)^i, i = 1…k. Each value is one period's
    cash flow: an amount, or per a time no longer than the period."""
    r, period = rate_arg(args[0])
    if r == -1:
        raise VxError("div-zero", "NPV with a rate of -100%")
    money = Money()
    longer = VxError("arg", "an NPV value per a period longer than the rate's")
    total = Fraction(0)
    for i, x in enumerate(args[1:], start=1):
        total += per_period(x, period, 0, money, longer) / (1 + r) ** i
    return Q(total, money.unit)


# ---------------------------------------------------------------------------
# Text (SPEC §13.3).


def floor_log10(a):
    """The decimal exponent of a positive Fraction, exactly."""
    e = len(str(a.numerator)) - len(str(a.denominator))
    while Fraction(10) ** e > a:
        e -= 1
    while Fraction(10) ** (e + 1) <= a:
        e += 1
    return e


def canonical(v):
    """SPEC §14.3: a number's JSON `value`. At most 34 significant digits,
    rounded half to even; no trailing fractional zeros, no grouping; plain
    for a decimal exponent from -6 to 33, else scientific."""
    if v == 0:
        return "0"
    sign = "-" if v < 0 else ""
    e = floor_log10(abs(v))
    q = round(abs(v) * Fraction(10) ** (33 - e))  # round half to even
    if q == 10**34:
        q, e = 10**33, e + 1
    digits = str(q).rstrip("0")
    if 0 <= e <= 33:
        whole = digits[: e + 1].ljust(e + 1, "0")
        rest = digits[e + 1 :]
        return sign + whole + ("." + rest if rest else "")
    if -6 <= e < 0:
        return sign + "0." + "0" * (-e - 1) + digits
    mantissa = digits[0] + ("." + digits[1:] if len(digits) > 1 else "")
    return f"{sign}{mantissa}e{e}"


def raw_text(x):
    """What a character function reads: text, or a plain number's canonical
    text; a quantity, a date or a bool is `type`."""
    if isinstance(x, str):
        return x
    if isinstance(x, Q) and x.plain():
        return canonical(x.v)
    raise VxError("type", "a character function takes text or a plain number")


def count(x, least):
    """A whole number of characters or a position, at least `least`."""
    if not (isinstance(x, Q) and x.plain() and x.v.denominator == 1):
        raise Unsupported("a count that isn't a plain whole number")
    if x.v < least:
        raise VxError("arg", f"must be {least} or more")
    return int(x.v)


def text_len(args):
    return Q(len(raw_text(args[0])))


def left(args):
    t = raw_text(args[0])
    n = count(args[1], 0) if len(args) > 1 else 1
    return t[:n]


def right(args):
    t = raw_text(args[0])
    n = count(args[1], 0) if len(args) > 1 else 1
    return t[len(t) - min(n, len(t)) :]


def mid(args):
    t = raw_text(args[0])
    start, n = count(args[1], 1), count(args[2], 0)
    return t[start - 1 : start - 1 + n]


def find(args):
    """Case-sensitive; `start` from 1 to the length + 1; an empty needle is
    found at `start`; no match is `not-found`."""
    needle, hay = raw_text(args[0]), raw_text(args[1])
    start = count(args[2], 1) if len(args) > 2 else 1
    if start > len(hay) + 1:
        raise VxError("arg", "the start is beyond the text")
    i = hay.find(needle, start - 1)
    if i < 0:
        raise VxError("not-found", "no match")
    return Q(i + 1)


def substitute(args):
    """Every occurrence of `old`, or only the `instance`th (counted left to
    right, not overlapping); an empty `old` changes nothing."""
    t, old, new = (raw_text(a) for a in args[:3])
    instance = count(args[3], 1) if len(args) > 3 else None
    if old == "":
        return t
    if instance is None:
        return t.replace(old, new)
    i = -len(old)
    for _ in range(instance):
        i = t.find(old, i + len(old))
        if i < 0:
            return t
    return t[:i] + new + t[i + len(old) :]


def upper(args):
    return raw_text(args[0]).upper()


def lower(args):
    return raw_text(args[0]).lower()


def proper(args):
    """A letter after a non-letter (or first) is capitalised, the others
    lowercased; a combining mark is part of the letter before it."""
    out = []
    after_letter = False
    for c in raw_text(args[0]):
        if unicodedata.category(c).startswith("M"):
            out.append(c)
            continue
        if c.isalpha():
            out.append(c.lower() if after_letter else c.upper())
        else:
            out.append(c)
        after_letter = c.isalpha()
    return "".join(out)


def trim(args):
    """Leading and trailing U+0020 removed, inner runs of it made one."""
    return " ".join(w for w in raw_text(args[0]).split(" ") if w)


def concat(args):
    """Display text joined: the oracle joins only text, whose display is
    itself (SPEC §11.2 shows the rest)."""
    if not all(isinstance(a, str) for a in args):
        raise Unsupported("CONCAT of a value other than text")
    return "".join(args)


NUMBER_FORMAT = re.compile(r"([#0,]*)(?:\.([0#]*))?(%?)")
DATE_TOKEN = re.compile(r"y+|m+|d+|[-/., ]", re.IGNORECASE)
MONTHS = "January February March April May June July August September October November December"
WEEKDAYS = "Monday Tuesday Wednesday Thursday Friday Saturday Sunday"


def number_format(fmt):
    """`int [. frac] [%]`: (int zeros, grouped, point, frac zeros, frac
    length, percent), or None."""
    m = NUMBER_FORMAT.fullmatch(fmt)
    if not m:
        return None
    whole, frac, pct = m.group(1), m.group(2), m.group(3)
    digits = whole.replace(",", "")
    if "," in whole and ("" in whole.split(",")):
        return None  # a comma at either end, or two together
    if not re.fullmatch(r"#*0*", digits) or not re.fullmatch(r"0*#*", frac or ""):
        return None
    if len(digits) + len(frac or "") == 0:
        return None
    return (
        digits.count("0"),
        "," in whole,
        frac is not None,
        (frac or "").count("0"),
        len(frac or ""),
        pct == "%",
    )


def format_number(v, f):
    int_zeros, grouped, point, frac_zeros, frac_len, pct = f
    if pct:
        v = v * 100
    scaled = abs(round_half_away(v, frac_len) * 10**frac_len)
    digits = str(int(scaled)).rjust(frac_len + 1, "0")
    whole, frac = digits[: len(digits) - frac_len], digits[len(digits) - frac_len :]
    frac = frac.rstrip("0").ljust(frac_zeros, "0")
    whole = whole.lstrip("0").rjust(int_zeros, "0")
    if grouped:
        # A comma before every third digit from the right.
        whole = ",".join(whole[max(i - 3, 0) : i] for i in range(len(whole), 0, -3)[::-1])
    sign = "-" if v < 0 and scaled != 0 else ""
    return sign + whole + ("." + frac if point else "") + ("%" if pct else "")


def date_format(fmt):
    """The tokens of a date format, or None."""
    tokens = DATE_TOKEN.findall(fmt)
    if "".join(tokens) != fmt or not any(t[0].isalpha() for t in tokens):
        return None
    for t in tokens:
        kind = t[0].lower()
        if (kind == "y" and len(t) not in (2, 4)) or (kind in "md" and len(t) > 4):
            return None
    return [t.lower() for t in tokens]


def format_date(d, tokens):
    month, weekday = MONTHS.split()[d.month - 1], WEEKDAYS.split()[d.weekday()]
    by_token = {
        "yyyy": f"{d.year:04}",
        "yy": f"{d.year % 100:02}",
        "mmmm": month,
        "mmm": month[:3],
        "mm": f"{d.month:02}",
        "m": str(d.month),
        "dddd": weekday,
        "ddd": weekday[:3],
        "dd": f"{d.day:02}",
        "d": str(d.day),
    }
    return "".join(by_token.get(t, t) for t in tokens)


def text(args):
    """TEXT(x, format): a number (in its own unit) in a number format, a
    date in a date format; any other `x`, or a format of the other kind,
    is `type`; any other format `arg`."""
    x, fmt = args
    if not isinstance(fmt, str):
        raise Unsupported("a format that isn't text")
    if not isinstance(x, (Q, datetime.date)):
        raise VxError("type", "TEXT formats a number or a date")
    number, date = number_format(fmt), date_format(fmt)
    if isinstance(x, Q) and number:
        return format_number(x.v, number)
    if isinstance(x, datetime.date) and date:
        return format_date(x, date)
    if number or date:
        raise VxError("type", "a format of the other kind")
    raise VxError("arg", "unsupported format")


# ---------------------------------------------------------------------------
# Maths (SPEC §8.3 rule 5, §13.4; Excel's MOD, FLOOR and CEILING formulas).


def in_first_unit(a, b):
    """SPEC §8.3 rule 5: `b`'s value in `a`'s unit. A plain `b` is taken
    in it; a time converts to another time; other units must be the same."""
    if b.plain() or a.unit == b.unit:
        return b.v
    ta, tb = a.time(), b.time()
    if ta and tb and a.money() == b.money() and ta[1] == tb[1]:
        return b.v * (DAYS[tb[0]] / DAYS[ta[0]]) ** tb[1]
    if a.plain() or any(k not in DAYS for k in list(a.unit) + list(b.unit)):
        raise VxError("unit-mismatch", "other dimensions")
    raise Unsupported("a conversion between these units")


def quotient(a, b):
    """a / b (b ≠ 0); SPEC §13.4: above 10^10000 in size it is `limit`."""
    q = a / b
    if abs(q) > Fraction(10) ** 10000:
        raise VxError("limit", "the quotient is out of range")
    return q


def mod(args):
    """Excel: MOD(n, d) = n - d*INT(n/d)."""
    a, b = args
    d = in_first_unit(a, b)
    if d == 0:
        raise VxError("div-zero", "MOD by 0")
    return Q(a.v - d * math.floor(quotient(a.v, d)), a.unit)


def multiple(up):
    """FLOOR (s·⌊x/s⌋) or CEILING (s·⌈x/s⌉), SPEC §13.4."""

    def f(args):
        x, s = args
        sv = in_first_unit(x, s)
        if sv == 0:
            if up:
                return Q(0, x.unit)
            raise VxError("div-zero", "FLOOR by 0")
        if x.v > 0 and sv < 0:
            raise VxError("domain", "a positive number with a negative significance")
        rounded = math.ceil if up else math.floor
        return Q(sv * rounded(quotient(x.v, sv)), x.unit)

    return f


def digits(args):
    """ROUND's number of digits: a whole number, 0 when left out."""
    if len(args) < 2:
        return 0
    d = args[1]
    if not d.plain():
        raise Unsupported("a digit count with a unit")
    if d.v.denominator != 1:
        raise VxError("arg", "the number of digits must be a whole number")
    return int(d.v)


def rounding(mode):
    """ROUND (half away from zero), ROUNDUP (away from zero), ROUNDDOWN
    (toward zero), ROUNDBANK (half to even, Python's `round`) at `digits`
    decimals; a negative count rounds left of the point. The unit is kept."""

    def f(args):
        x = args[0]
        scale = Fraction(10) ** digits(args)
        y = x.v * scale
        if mode == "bank":
            r = round(y)
        elif mode == "half":
            r = math.floor(abs(y) + Fraction(1, 2))
        elif mode == "up":
            r = math.ceil(abs(y))
        else:
            r = math.floor(abs(y))
        if mode != "bank" and y < 0:
            r = -r
        return Q(r / scale, x.unit)

    return f


def same_unit(args):
    """The one unit of an aggregate's arguments (the oracle converts none)."""
    units = {tuple(sorted(a.unit.items())) for a in args}
    if len(units) > 1:
        raise Unsupported("an aggregate of different units")
    return args[0].unit if args else {}


def total(args):
    return Q(sum((a.v for a in args), Fraction(0)), same_unit(args))


def product(args):
    if any(not a.plain() for a in args):
        raise Unsupported("a product of quantities")
    return Q(math.prod((a.v for a in args), start=Fraction(1)))


def extreme(pick):
    def f(args):
        unit = same_unit(args)
        return Q(pick(a.v for a in args) if args else 0, unit)

    return f


def average(args):
    if not args:
        raise VxError("div-zero", "the average of no values")
    return Q(total(args).v / len(args), same_unit(args))


def median(args):
    if not args:
        raise VxError("domain", "the median of no values")
    unit = same_unit(args)
    v = sorted(a.v for a in args)
    m = len(v) // 2
    return Q(v[m] if len(v) % 2 else (v[m - 1] + v[m]) / 2, unit)


def plain_power(args):
    """POWER(a, b) = a^b: exact for a whole b; else 50 digits."""
    a, b = args
    if not (a.plain() and b.plain()):
        raise Unsupported("a power of a quantity")
    if b.v.denominator == 1:
        if a.v == 0 and b.v < 0:
            raise VxError("div-zero", "zero to a negative power")
        return Q(a.v ** int(b.v))
    if a.v < 0:
        raise VxError("domain", "a negative number to a fractional power")
    if a.v == 0:
        return Q(0)
    return Q(Fraction(digits50(lambda d: (d(b.v) * d(a.v).ln()).exp())))


def digits50(f):
    """`f` computed with `decimal` at 50 significant digits; `f` takes the
    converter from a Fraction to a Decimal."""
    with localcontext() as ctx:
        ctx.prec = 50

        def d(x):
            return Decimal(x.numerator) / Decimal(x.denominator)

        return f(d)


def logarithm(args):
    """LOG(x, [base]): base 10 when left out; LOG(x, 1) divides by ln 1 = 0."""
    x = args[0]
    base = args[1] if len(args) > 1 else Q(10)
    if not (x.plain() and base.plain()):
        raise VxError("unit-mismatch", "LOG needs plain numbers")
    if x.v <= 0 or base.v <= 0:
        raise VxError("domain", "LOG needs positive numbers")
    if base.v == 1:
        raise VxError("div-zero", "LOG to base 1")
    return Q(Fraction(digits50(lambda d: d(x.v).ln() / d(base.v).ln())))


def square_root(args):
    x = args[0]
    if not x.plain():
        raise Unsupported("the square root of a quantity")
    if x.v < 0:
        raise VxError("domain", "the square root of a negative number")
    return Q(Fraction(digits50(lambda d: d(x.v).sqrt())))


def absolute(args):
    return Q(abs(args[0].v), args[0].unit)


def integer(args):
    return Q(math.floor(args[0].v), args[0].unit)


MATHS_FUNCTIONS = {
    "MOD": mod,
    "FLOOR": multiple(False),
    "CEILING": multiple(True),
    "ROUND": rounding("half"),
    "ROUNDUP": rounding("up"),
    "ROUNDDOWN": rounding("down"),
    "ROUNDBANK": rounding("bank"),
    "INT": integer,
    "ABS": absolute,
    "POWER": plain_power,
    "SQRT": square_root,
    "LOG": logarithm,
    "SUM": total,
    "PRODUCT": product,
    "MIN": extreme(min),
    "MAX": extreme(max),
    "AVERAGE": average,
    "MEDIAN": median,
}


# ---------------------------------------------------------------------------
# Dates (SPEC §8.4, §13.5; Excel's DATE, WEEKDAY, EDATE, EOMONTH, DAYS pages).
# Python's proleptic Gregorian `datetime.date` covers 0001-01-01 … 9999-12-31.

LAST_ORDINAL = datetime.date(9999, 12, 31).toordinal()
# 400 Gregorian years are exactly 146,097 days.
CYCLE_DAYS = 146097


def whole(x, what):
    """A whole number argument (SPEC §13.4): a fraction or a unit is `arg`,
    a value of another kind `type` (§12.1)."""
    if isinstance(x, (bool, str, datetime.date)):
        raise VxError("type", f"{what} must be a whole number")
    x = number(x)
    if not x.plain() or x.v.denominator != 1:
        raise VxError("arg", f"{what} must be a whole number")
    return int(x.v)


def a_date(x):
    if not isinstance(x, datetime.date):
        raise VxError("type", "a date is needed")
    return x


def first_of_month(y, m):
    """The ordinal of the 1st of month `m` (any whole number) of year `y`
    (any whole number), shifted by whole 400-year cycles into Python's range."""
    total = y * 12 + m - 1
    y, m = divmod(total, 12)
    k = -((y - 1) // 400)
    return datetime.date(y + 400 * k, m + 1, 1).toordinal() - CYCLE_DAYS * k


def from_ordinal(n):
    if not 1 <= n <= LAST_ORDINAL:
        raise VxError("domain", "date is out of range")
    return datetime.date.fromordinal(n)


def date_of(args):
    """Excel: the month and the day roll over; the range applies to the result.
    In Excel mode (Excel's DATE page) a year from 0 to 1899 adds 1900, and one
    below 0 or from 10000 is #NUM!."""
    y, m, d = (whole(a, "a date part") for a in args)
    if EXCEL is not None:
        if not 0 <= y <= 9999:
            raise VxError("domain", "Excel's DATE takes a year from 0 to 9999")
        y += 1900 if y < 1900 else 0
    return from_ordinal(first_of_month(y, m) + d - 1)


def weekday(args):
    d = a_date(args[0])
    t = whole(args[1], "the type") if len(args) > 1 else 1
    iso = d.isoweekday()  # Monday 1 … Sunday 7
    if t == 1:
        return Q(iso % 7 + 1)
    if t == 2:
        return Q(iso)
    if t == 3:
        return Q(iso - 1)
    if 11 <= t <= 17:
        return Q((iso - (t - 10)) % 7 + 1)
    raise VxError("domain", "a WEEKDAY type Excel doesn't have")


def months_later(d, n, last):
    """The date `n` calendar months after `d`: its day clamped to the month's
    length, or the month's last day."""
    start = first_of_month(d.year, d.month + n)
    length = first_of_month(d.year, d.month + n + 1) - start
    return from_ordinal(start + (length if last else min(d.day, length)) - 1)


def edate(args):
    return months_later(a_date(args[0]), whole(args[1], "the months"), False)


def eomonth(args):
    return months_later(a_date(args[0]), whole(args[1], "the months"), True)


def days_between(args):
    end, start = a_date(args[0]), a_date(args[1])
    return Q(end.toordinal() - start.toordinal(), {"day": 1})


def date_part(part):
    """YEAR, MONTH or DAY; in Excel mode a number is read on Excel's calendar."""
    i = ("year", "month", "day").index(part)

    def f(args):
        if EXCEL is not None and isinstance(args[0], Q):
            return Q(excel_parts(args[0])[i])
        return Q(getattr(a_date(args[0]), part))

    return f


DATE_FUNCTIONS = {
    "DATE": date_of,
    "WEEKDAY": weekday,
    "EDATE": edate,
    "EOMONTH": eomonth,
    "DAYS": days_between,
    "YEAR": date_part("year"),
    "MONTH": date_part("month"),
    "DAY": date_part("day"),
}


# ---------------------------------------------------------------------------
# Logic, lookups and the last maths functions (SPEC §5, §12.1, §13.1, §13.4;
# Excel's IF, IFS, SWITCH, IFERROR, IFNA, IS functions, SIGN, EXP, LN, LOG10,
# PI pages). No implicit conversion (§5): a condition is a bool.


def kind_of(x):
    if isinstance(x, bool):
        return "bool"
    if isinstance(x, Q):
        return "number"
    if isinstance(x, str):
        return "text"
    if isinstance(x, datetime.date):
        return "date"
    if isinstance(x, ErrVal):
        return "error"
    return "list"


def ordered(a, b):
    """`a` and `b` as two values that compare (§5): the same kind; numbers in
    the same unit (a plain number and a unit are `unit-mismatch`); text by
    code point, as Python compares `str`."""
    ka, kb = kind_of(a), kind_of(b)
    if ka != kb or ka == "list":
        raise VxError("type", f"cannot compare {ka} with {kb}")
    if ka == "number":
        if a.unit != b.unit:
            if a.plain() or b.plain():
                raise VxError("unit-mismatch", "a unit and a plain number")
            raise Unsupported("a comparison across units")
        return a.v, b.v
    return a, b


def compare_values(op, a, b):
    x, y = ordered(a, b)
    return {
        "==": x == y,
        "!=": x != y,
        "<": x < y,
        ">": x > y,
        "<=": x <= y,
        ">=": x >= y,
    }[op]


def matches(a, b):
    """A lookup's or `SWITCH`'s match: values of other kinds never match."""
    return kind_of(a) == kind_of(b) and compare_values("==", a, b)


def condition(x, what):
    if not isinstance(x, bool):
        raise VxError("type", f"{what} must be true or false")
    return x


def lazy_if(args):
    if condition(evaluate(args[0]), "the IF condition"):
        return evaluate(args[1])
    return evaluate(args[2]) if len(args) > 2 else False


def lazy_ifs(args):
    if len(args) % 2:
        raise VxError("arg", "IFS takes condition, value pairs")
    for i in range(0, len(args), 2):
        if condition(evaluate(args[i]), "an IFS condition"):
            return evaluate(args[i + 1])
    raise VxError("not-found", "no IFS condition is true")


def lazy_switch(args):
    subject = evaluate(args[0])
    pairs = args[1:]
    for i in range(0, len(pairs) - 1, 2):
        if matches(subject, evaluate(pairs[i])):
            return evaluate(pairs[i + 1])
    if len(pairs) % 2:
        return evaluate(pairs[-1])
    raise VxError("not-found", "no SWITCH case matches")


class ErrVal:
    """An error held in a list (SPEC §12.2)."""

    def __init__(self, error):
        self.error = error


def held(arg):
    try:
        return evaluate(arg)
    except VxError as e:
        return ErrVal(e)


def caught(arg, codes=None):
    """`arg`'s value, or the VxError it raises when its code is in `codes`
    (any code when None)."""
    try:
        return evaluate(arg), None
    except VxError as e:
        if codes is None or e.code in codes:
            return None, e
        raise


def lazy_iferror(args):
    value, error = caught(args[0])
    return evaluate(args[1]) if error else value


def lazy_ifna(args):
    value, error = caught(args[0], ("not-found",))
    return evaluate(args[1]) if error else value


def is_kind(test):
    """ISERROR, ISNUMBER, ISTEXT, ISBLANK: they look at an error too."""

    def f(args):
        value, error = caught(args[0])
        return test(value, error)

    return f


def bools(name, args):
    out = []
    for a in args:
        for x in a if isinstance(a, list) else [a]:
            if isinstance(x, ErrVal):
                raise x.error
            if not isinstance(x, bool):
                raise VxError("type", f"an {name} argument must be true or false")
            out.append(x)
    return out


def logical_not(args):
    return not condition(args[0], "the NOT argument")


def lazy_xlookup(args):
    """§12.2: an error key never matches; the value is read when its key
    matches, the fallback only when nothing does."""
    key, keys, values = (evaluate(a) for a in args[:3])
    if not (isinstance(keys, list) and isinstance(values, list)):
        raise Unsupported("XLOOKUP of anything but lists")
    if len(keys) != len(values):
        raise VxError("arg", "lists of different lengths")
    for k, v in zip(keys, values):
        if not isinstance(k, ErrVal) and matches(key, k):
            if isinstance(v, ErrVal):
                raise v.error
            return v
    if len(args) > 3:
        return evaluate(args[3])
    raise VxError("not-found", "no key matches")


# §9.3 step 3 with §4.4's numbers: `,` groups (a first group of 1 to 3
# digits not starting with 0, then groups of three), `_` between digits,
# `.5`, an exponent, a percent.
PLAIN_NUMBER = re.compile(
    r"-?(?:[1-9]\d{0,2}(?:,\d{3})+(?:\.\d+)?|\d+(?:_\d+)*(?:\.\d+(?:_\d+)*)?|\.\d+(?:_\d+)*)"
    r"(?:[eE][-+]?\d+)?%?"
)


def value_of(args):
    """VALUE: a number or a date as it is; text read as a plain data cell
    (§9.3: `,` grouping, a percent); anything else is `type`."""
    x = args[0]
    if isinstance(x, (Q, datetime.date)) and not isinstance(x, bool):
        return x
    if not isinstance(x, str):
        raise VxError("type", "VALUE takes text, a number or a date")
    t = x.strip()
    if not PLAIN_NUMBER.fullmatch(t):
        digits = any(c.isdigit() for c in t)
        if (digits and any(c.isalpha() for c in t)) or DATE.fullmatch(t) or t.startswith("+"):
            # A quantity, a date, a `+` sign: not the oracle's subset.
            raise Unsupported("text the oracle doesn't read as a number")
        # §9.3: `(500)`, `5.`, `0,001` are text.
        raise VxError("type", "not a number")
    v = Fraction(t.rstrip("%").replace(",", "").replace("_", ""))
    return Q(v / 100 if t.endswith("%") else v)


def sign(args):
    x = args[0]
    if not isinstance(x, Q) or isinstance(x, bool):
        raise VxError("type", "the value must be a number")
    return Q((x.v > 0) - (x.v < 0))


def plain(x):
    if not x.plain():
        raise VxError("unit-mismatch", "the value must be a plain number")
    return x.v


# §8.1: a result beyond 10^±10000 is `limit`; ln(10) to 50 digits.
LN_LIMIT = 10000


def exponential(args):
    v = plain(args[0])
    # |v| · log10(e) past 10000 is out of range (log10(e) < 0.4343).
    if abs(v) * Fraction(4343, 10000) > LN_LIMIT + 1:
        raise VxError("limit", "the result is out of range")
    return Q(Fraction(digits50(lambda d: d(v).exp())))


def logarithm_of(base):
    def f(args):
        v = plain(args[0])
        if v <= 0:
            raise VxError("domain", "a logarithm of a number that isn't positive")
        if base is None:
            return Q(Fraction(digits50(lambda d: d(v).ln())))
        return Q(Fraction(digits50(lambda d: d(v).ln() / d(Fraction(base)).ln())))

    return f


# π to 50 decimals.
PI_50 = Fraction("3.14159265358979323846264338327950288419716939937510")


LAZY_FUNCTIONS = {
    "IF": lazy_if,
    "IFS": lazy_ifs,
    "SWITCH": lazy_switch,
    "IFERROR": lazy_iferror,
    "IFNA": lazy_ifna,
    "XLOOKUP": lazy_xlookup,
    "ISERROR": is_kind(lambda v, e: e is not None),
    "ISNUMBER": is_kind(lambda v, e: isinstance(v, Q)),
    "ISTEXT": is_kind(lambda v, e: isinstance(v, str)),
    # The oracle has no blank values.
    "ISBLANK": is_kind(lambda v, e: False),
}

RAW_FUNCTIONS = {
    **DATE_FUNCTIONS,
    "AND": lambda args: all(bools("AND", args)),
    "OR": lambda args: any(bools("OR", args)),
    "XOR": lambda args: sum(bools("XOR", args)) % 2 == 1,
    "NOT": logical_not,
    "VALUE": value_of,
    "SIGN": sign,
}

LAST_MATHS = {
    "EXP": exponential,
    "LN": logarithm_of(None),
    "LOG10": logarithm_of(10),
    "PI": lambda args: Q(PI_50),
}


TEXT_FUNCTIONS = {
    "LEN": text_len,
    "LEFT": left,
    "RIGHT": right,
    "MID": mid,
    "FIND": find,
    "SUBSTITUTE": substitute,
    "UPPER": upper,
    "LOWER": lower,
    "PROPER": proper,
    "TRIM": trim,
    "CONCAT": concat,
    "TEXT": text,
}

ARITY = {
    "FV": (3, 5),
    "PV": (3, 5),
    "PMT": (3, 5),
    "NPV": (2, None),
    "LEN": (1, 1),
    "LEFT": (1, 2),
    "RIGHT": (1, 2),
    "MID": (3, 3),
    "FIND": (2, 3),
    "SUBSTITUTE": (3, 4),
    "UPPER": (1, 1),
    "LOWER": (1, 1),
    "PROPER": (1, 1),
    "TRIM": (1, 1),
    "CONCAT": (1, None),
    "TEXT": (2, 2),
    "MOD": (2, 2),
    "FLOOR": (2, 2),
    "CEILING": (2, 2),
    "ROUND": (1, 2),
    "ROUNDUP": (1, 2),
    "ROUNDDOWN": (1, 2),
    "ROUNDBANK": (1, 2),
    "INT": (1, 1),
    "ABS": (1, 1),
    "POWER": (2, 2),
    "SQRT": (1, 1),
    "LOG": (1, 2),
    "SUM": (1, None),
    "PRODUCT": (1, None),
    "MIN": (1, None),
    "MAX": (1, None),
    "AVERAGE": (1, None),
    "MEDIAN": (1, None),
    "DATE": (3, 3),
    "WEEKDAY": (1, 2),
    "EDATE": (2, 2),
    "EOMONTH": (2, 2),
    "DAYS": (2, 2),
    "YEAR": (1, 1),
    "MONTH": (1, 1),
    "DAY": (1, 1),
    "IF": (2, 3),
    "IFS": (2, None),
    "SWITCH": (3, None),
    "IFERROR": (2, 2),
    "IFNA": (2, 2),
    "ISERROR": (1, 1),
    "ISNUMBER": (1, 1),
    "ISTEXT": (1, 1),
    "ISBLANK": (1, 1),
    "AND": (1, None),
    "OR": (1, None),
    "XOR": (1, None),
    "NOT": (1, 1),
    "XLOOKUP": (3, 4),
    "VALUE": (1, 1),
    "SIGN": (1, 1),
    "EXP": (1, 1),
    "LN": (1, 1),
    "LOG10": (1, 1),
    "PI": (0, 0),
}
FUNCTIONS = {
    "FV": fv,
    "PV": pv,
    "PMT": pmt,
    "NPV": npv,
    **TEXT_FUNCTIONS,
    **MATHS_FUNCTIONS,
    **RAW_FUNCTIONS,
    **LAST_MATHS,
    **LAZY_FUNCTIONS,
}


# ---------------------------------------------------------------------------
# Output.


def unit_text(unit):
    """vinex's JSON `unit`: `USD`, `USD/month`, `month^-1`; None when plain."""
    if not unit:
        return None
    up = [k if e == 1 else f"{k}^{e}" for k, e in unit.items() if e > 0]
    down = [k if e == -1 else f"{k}^{-e}" for k, e in unit.items() if e < 0]
    if not up:
        return "*".join(f"{k}^{e}" for k, e in unit.items())
    return "*".join(up) + "".join("/" + d for d in down)


def quoted(t):
    """Text as vinex shows it: `"…"`, with `\\`, `"`, newline and tab escaped."""
    escaped = t.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
    return '"' + escaped.replace("\t", "\\t") + '"'


def show(x):
    """The value as the oracle prints it: text quoted; a number as the
    fraction (when short) and a 13-place decimal, each with its unit."""
    if isinstance(x, bool):
        return "true" if x else "false"
    if isinstance(x, str):
        return quoted(x)
    if isinstance(x, datetime.date):
        return x.isoformat()
    if isinstance(x, list):
        raise Unsupported("a list as the result")
    u = unit_text(x.unit)
    suffix = f" {u}" if u else ""
    lines = []
    frac = short_fraction(x.v)
    if frac is not None:
        lines.append(frac + suffix)
    lines.append(decimal(x.v, 13) + suffix)
    return "\n".join(lines)


def short_fraction(v):
    """`p/q`, or None when it would pass 200 characters (checked on the
    bit lengths, before any digit is built)."""
    bits = v.numerator.bit_length() + v.denominator.bit_length()
    if bits > 600:  # 600 bits are about 181 digits
        return None
    return f"{v.numerator}/{v.denominator}"


def round_half_away(x, places):
    scale = 10**places
    y = abs(x) * scale
    n = int(y)
    if y - n >= Fraction(1, 2):
        n += 1
    return Fraction(n if x >= 0 else -n, scale)


def decimal(x, places):
    r = round_half_away(x, places)
    scaled = abs(r.numerator * 10**places // r.denominator)
    digits = str(scaled).rjust(places + 1, "0")
    sign = "-" if r < 0 else ""
    if places == 0:
        return sign + digits
    return f"{sign}{digits[:-places]}.{digits[-places:]}"


def compute(text, declared=()):
    try:
        return evaluate(Parser(text, declared).parse())
    except ZeroDivisionError:
        raise VxError("div-zero", "division by zero")


# ---------------------------------------------------------------------------
# Excel mode (SPEC §10.2): a grid's cells, dates as serial numbers on Excel's
# 1900 calendar, and each argument converted by what its parameter takes.


class Blank:
    """An empty cell."""


BLANK = Blank()


class Formula:
    """A formula cell, evaluated when a case reads it."""

    def __init__(self, text, declared):
        self.text, self.declared = text, declared


# The cells of the grid being checked ({"A1": value or Formula}); None
# outside Excel mode.
EXCEL = None
# The formula cells being evaluated: reading one again is a cycle.
READING = set()


def read_cell(ref):
    """Cell `ref` of the grid being checked: its data, its formula's value, or
    a blank when nothing is written there."""
    v = EXCEL.get(ref, BLANK)
    if not isinstance(v, Formula):
        return v
    if ref in READING:
        raise Unsupported("a cycle of formula cells")
    READING.add(ref)
    try:
        return evaluate(Parser(v.text, v.declared).parse())
    finally:
        READING.discard(ref)


def grid_cells(lines, declared):
    """Each grid's cells, by grid name: data cells as Excel mode reads them
    (SPEC §9.3), formula cells to evaluate when read."""
    grids, grid = {}, None
    for line in lines:
        if line.startswith("grid "):
            grid = line[len("grid ") :].strip()
            grids[grid] = {}
        elif line.strip() and not line[0].isspace():
            grid = None
        elif grid and not line.lstrip().startswith("#"):
            cell = grid_cell(grid, line)
            if cell:
                ref, rest = cell[0].split(".")[1], cell[1]
                if rest.startswith("="):
                    grids[grid][ref] = Formula(rest[1:].split(" # =>")[0].strip(), declared)
                else:
                    grids[grid][ref] = data_cell(rest.split(" #")[0])
    return grids
CELL = re.compile(r"[A-Z]{1,3}[0-9]+")
# Excel's 1900 date system, from Microsoft's pages, not from vinex: "January 1,
# 1900 is serial number 1" (YEAR, MONTH, DAY) and Excel "incorrectly assumes
# that the year 1900 is a leap year", so its 29 February 1900 is serial 60 and
# from 1 March 1900 a serial counts one day more than the days since 1 January.
# Serial 0, the day before serial 1, is "1900-01-00" (SPEC §10.2).
JAN_1900 = datetime.date(1900, 1, 1).toordinal()
MAR_1900 = datetime.date(1900, 3, 1).toordinal()
NUMERIC = re.compile(r"-?[0-9]+(\.[0-9]+)?%?")


def data_cell(text):
    """A grid cell's text as Excel mode reads it (SPEC §9.3)."""
    t = text.strip()
    if t == "":
        return BLANK
    if t.lower() in ("true", "false"):
        return t.lower() == "true"
    if DATE.fullmatch(t):
        return datetime.date(*(int(g) for g in DATE.fullmatch(t).groups()))
    if NUMERIC.fullmatch(t):
        return Q(Fraction(t[:-1]) / 100) if t.endswith("%") else Q(Fraction(t))
    if len(t) >= 2 and t[0] == t[-1] == '"':
        return string_token(t, 0)[0]
    return t


def serial(d):
    n = d.toordinal()
    if n < JAN_1900:
        raise Unsupported("a serial of a date before 1900")
    return Q(n - JAN_1900 + 1 + (n >= MAR_1900))


def serial_date(x):
    """The date of serial `x`; its fraction is a time of the day."""
    n = math.floor(x.v)
    if n < 0:
        raise VxError("domain", "a negative date serial")
    if n in (0, 60):
        raise Unsupported("serial 0 or 60, no date on Excel's calendar")
    return from_ordinal(JAN_1900 + n - 1 if n < 60 else MAR_1900 + n - 61)


def excel_parts(x):
    """(year, month, day) of serial `x` on Excel's calendar."""
    n = math.floor(x.v)
    if n < 0:
        raise VxError("domain", "a negative date serial")
    if n > 60:
        d = serial_date(x)
        return d.year, d.month, d.day
    return (1900, 1, n) if n <= 31 else (1900, 2, n - 31)


def excel_number(x):
    """`x` where a number is needed."""
    if isinstance(x, Blank):
        return Q(0)
    if isinstance(x, bool):
        return Q(int(x))
    if isinstance(x, datetime.date):
        return serial(x)
    if isinstance(x, str):
        v = data_cell(x)
        if isinstance(v, datetime.date):
            return serial(v)
        if not isinstance(v, Q):
            raise VxError("type", "text that is no number")
        return v
    return x


def excel_date(x):
    """`x` where a date is needed."""
    if isinstance(x, datetime.date):
        return x
    if isinstance(x, str):
        v = data_cell(x)
        if isinstance(v, datetime.date):
            return v
        if not isinstance(v, Q):
            raise VxError("type", "text that is no date")
        return serial_date(v)
    return serial_date(excel_number(x))


def general(v):
    """Excel's General format (SPEC §10.2): at most 15 significant digits,
    rounded half away from zero, no trailing zeros; scientific when the
    rounded magnitude is at least 10^15 or below 10^-9."""
    if v == 0:
        return "0"
    sign = "-" if v < 0 else ""
    e = floor_log10(abs(v))
    q = round_half_away(abs(v) / Fraction(10) ** (e - 14), 0)
    if q == 10**15:
        q, e = q / 10, e + 1
    digits = str(int(q)).rstrip("0")
    if e >= 15 or e < -9:
        mantissa = digits[0] + ("." + digits[1:] if len(digits) > 1 else "")
        return f"{sign}{mantissa}E{'-' if e < 0 else '+'}{abs(e):02d}"
    if e >= 0:
        whole = digits[: e + 1].ljust(e + 1, "0")
        rest = digits[e + 1 :]
        return sign + whole + ("." + rest if rest else "")
    return sign + "0." + "0" * (-e - 1) + digits


def excel_text(x):
    """`x` where text is needed: a number in General format, TRUE or FALSE,
    a date's serial, a blank's ""."""
    if isinstance(x, Blank):
        return ""
    if isinstance(x, bool):
        return "TRUE" if x else "FALSE"
    if isinstance(x, datetime.date):
        return general(serial(x).v)
    if isinstance(x, Q):
        if not x.plain():
            raise VxError("type", "a quantity where text is needed")
        return general(x.v)
    return x


# Each text function's text parameters ("*": all); its others are numbers.
EXCEL_TEXTS = {
    "LEN": "*",
    "UPPER": "*",
    "LOWER": "*",
    "PROPER": "*",
    "TRIM": "*",
    "CONCAT": "*",
    "LEFT": (0,),
    "RIGHT": (0,),
    "MID": (0,),
    "SUBSTITUTE": (0, 1, 2),
    "FIND": (0, 1),
}

EXCEL_DATES = {"YEAR": "*", "MONTH": "*", "DAY": "*", "DAYS": "*", "WEEKDAY": 0, "EDATE": 0, "EOMONTH": 0}


# The whole-number parameters ("*": all), whose fractions Excel truncates.
EXCEL_WHOLES = {
    "DATE": "*",
    "LEFT": (1,),
    "RIGHT": (1,),
    "MID": (1, 2),
    "FIND": (2,),
    "SUBSTITUTE": (3,),
    "ROUND": (1,),
    "ROUNDUP": (1,),
    "ROUNDDOWN": (1,),
    "ROUNDBANK": (1,),
    "WEEKDAY": (1,),
    "EDATE": (1,),
    "EOMONTH": (1,),
}


def excel_arg(name, i, x):
    """Argument `i` of `name` as Excel mode converts it (SPEC §10.2)."""
    if isinstance(x, list):
        return x
    if name in ("YEAR", "MONTH", "DAY"):
        # A date, or a date's text, is that date; anything else its serial.
        v = data_cell(x) if isinstance(x, str) else x
        return v if isinstance(v, datetime.date) else excel_number(x)
    if EXCEL_WHOLES.get(name) == "*" or i in EXCEL_WHOLES.get(name, ()):
        x = excel_number(x)
        return Q(math.trunc(x.v), x.unit) if x.plain() else x
    if EXCEL_DATES.get(name) in ("*", i):
        return excel_date(x)
    if name in EXCEL_TEXTS:
        texts = EXCEL_TEXTS[name]
        return excel_text(x) if texts == "*" or i in texts else excel_number(x)
    if name in MATHS_FUNCTIONS or name in ("DATE", "WEEKDAY", "EDATE", "EOMONTH"):
        return excel_number(x)
    return x


def excel_operator(e):
    """An operator in Excel mode: a date moved by a number stays a date, two
    dates' difference is a number, a date anywhere else is its serial."""
    if e[0] == "neg":
        x = excel_number(evaluate(e[1]))
        return Q(-x.v, x.unit)
    op, a, b = e[1], evaluate(e[2]), evaluate(e[3])
    if e[0] == "cmp":
        # A blank is the other side's empty value; text compares in
        # lowercase; a date beside a number is its serial.
        empty = {str: "", bool: False}
        if isinstance(a, Blank):
            a = empty.get(type(b), Q(0))
        if isinstance(b, Blank):
            b = empty.get(type(a), Q(0))
        if isinstance(a, str) and isinstance(b, str):
            a, b = a.lower(), b.lower()
        if isinstance(a, datetime.date) != isinstance(b, datetime.date):
            a, b = excel_number(a), excel_number(b)
        return compare_values(op, a, b)
    a = a if isinstance(a, datetime.date) else excel_number(a)
    b = b if isinstance(b, datetime.date) else excel_number(b)
    da, db = isinstance(a, datetime.date), isinstance(b, datetime.date)
    moved = None
    if op in "+-" and da and not db:
        moved = (a, b.v if op == "+" else -b.v)
    elif op == "+" and db and not da:
        moved = (b, a.v)
    elif op == "-" and da and db:
        return Q(a.toordinal() - b.toordinal())
    if moved:
        if moved[1].denominator != 1:
            raise VxError("type", "dates move by whole days")
        return from_ordinal(moved[0].toordinal() + int(moved[1]))
    return arithmetic(op, excel_number(a), excel_number(b))


# ---------------------------------------------------------------------------
# --check: the `# ref closed-form` references of characterisation files.


def parse_stated(text):
    """`!code`, `"text"`, `YYYY-MM-DD`, `true`, `false`, or `<number> [unit]`
    with a fraction or a decimal.
    Returns (kind, value, places, unit)."""
    if text.startswith("!"):
        return ("error", text[1:], None, None)
    if text.startswith('"'):
        value, end = string_token(text, 0)
        if end != len(text):
            raise ValueError("text after the closing quote")
        return ("text", value, None, None)
    if DATE.fullmatch(text):
        return ("date", text, None, None)
    if text in ("true", "false"):
        return ("bool", text == "true", None, None)
    number, _, unit = text.partition(" ")
    unit = unit or None
    if "/" in number:
        p, q = number.split("/")
        return ("fraction", Fraction(int(p), int(q)), None, unit)
    places = len(number.partition(".")[2])
    return ("decimal", Fraction(number), places, unit)


def compare(stated, tolerance, text, declared=()):
    """None when the oracle agrees with `stated`; otherwise the oracle's
    value written as `stated` is."""
    kind, value, places, unit = stated
    try:
        x = compute(text, declared)
    except VxError as e:
        return None if kind == "error" and e.code == value else f"!{e.code}"
    if isinstance(x, list):
        raise Unsupported("a list as the result")
    if isinstance(x, bool):
        return None if kind == "bool" and x == value else show(x)
    if isinstance(x, str):
        return None if kind == "text" and x == value else quoted(x)
    if isinstance(x, datetime.date):
        return None if kind == "date" and x.isoformat() == value else x.isoformat()
    u = unit_text(x.unit)
    suffix = f" {u}" if u else ""
    if kind in ("error", "text", "date", "bool"):
        return decimal(x.v, 13) + suffix
    if kind == "fraction":
        same = x.v == value
        shown = short_fraction(x.v) or decimal(x.v, 13) + " (fraction too long to show)"
    elif tolerance:
        same = abs(x.v - value) <= abs(value) * tolerance
        shown = decimal(x.v, places)
    else:
        same = round_half_away(x.v, places) == value
        shown = decimal(x.v, places)
    return None if same and u == unit else shown + suffix


def check_file(path):
    """The failures of one file, each `<file>:<line>: <name>: <what>`."""
    with open(path, encoding="utf-8") as f:
        lines = f.read().splitlines()
    # `unit seat`: a base unit of the file's own.
    declared = [x.split()[1] for x in lines if len(x.split()) == 2 and x.split()[0] == "unit"]
    # `unit quarter = 3 months`: a time unit of the file's own, its size in
    # days (SPEC §8.3), read while the file is checked.
    times = {}
    for x in lines:
        words = x.split()
        if len(words) == 5 and words[0] == "unit" and words[2] == "=" and time_unit(words[4]):
            try:
                size = Fraction(words[3].replace("_", ""))
            except ValueError:
                continue  # not a size the oracle reads: its uses are unsupported
            times[words[1]] = size * DAYS[time_unit(words[4])]
    DAYS.update(times)
    try:
        return check_lines(path, lines, declared)
    finally:
        for name in times:
            del DAYS[name]


def check_lines(path, lines, declared):
    """The failures of the file `path`, read as `lines`."""
    global EXCEL
    failures = []
    waiting = []  # (line, stated text, tolerance) of closed-form references
    in_block = False
    grid = None  # the grid whose indented lines these are
    grids = grid_cells(lines, declared)
    cells = {}  # its cells
    for n, line in enumerate(lines, start=1):
        if line.startswith("grid "):
            grid = line[len("grid ") :].strip()
            cells = grids[grid]
        elif line.strip() and not line[0].isspace():
            grid = None
        # A grid's references are indented with its cells.
        if grid and line.lstrip().startswith("#"):
            line = line.lstrip()
        if malformed(line):
            failures.append(f"{path}:{n}: malformed reference: `{line}`")
            continue
        if line.startswith("# ref ") or line.startswith("# vinex-rule §"):
            in_block = True
            rest = line[len("# ref ") :]
            for prefix, tolerance in (
                ("closed-form ~1e-12 = ", Fraction(1, 10**12)),
                ("closed-form = ", None),
            ):
                if rest.startswith(prefix):
                    waiting.append((n, rest[len(prefix) :], tolerance))
                    break
            continue
        if not in_block:
            continue
        in_block = False
        cell = grid_cell(grid, line) if grid else None
        if cell:
            name, expr = cell
            sep = expr.startswith("=")
            expr = expr[1:]
        else:
            name, sep, expr = line.partition(" = ")
        if not sep or name.startswith("#"):
            failures.extend(dangling(path, waiting))
            waiting = []
            continue
        expr = expr.split(" # =>")[0].strip()
        for r, stated, tolerance in waiting:
            where = f"{path}:{r}: {name.strip()}"
            try:
                parsed = parse_stated(stated)
            except (ValueError, ZeroDivisionError, Unsupported):
                failures.append(f"{where}: unreadable stated value `{stated}`")
                continue
            EXCEL = cells if cell else None
            try:
                got = compare(parsed, tolerance, expr, declared)
            except Unsupported as e:
                failures.append(f"{where}: unsupported expression `{expr}`: {e}")
                continue
            finally:
                EXCEL = None
            if got is not None:
                failures.append(f"{where}: stated {stated}, oracle {got}")
        waiting = []
    failures.extend(dangling(path, waiting))
    return failures


def grid_cell(grid, line):
    """A grid line `REF: …`: the cell's name (`g.B1`) and the rest, or None."""
    ref, sep, rest = line.strip().partition(":")
    if not sep or not ref.isascii() or not ref.isalnum():
        return None
    return f"{grid}.{ref}", rest.strip()


def malformed(line):
    """A line that reads as a reference but isn't written exactly: indented,
    `#ref`, or `# vinex-rule` without `§`."""
    t = line.lstrip()
    if not t.startswith("#"):
        return False
    body = t[1:].lstrip()
    looks = body.startswith(("ref ", "ref:", "vinex-rule"))
    return looks and not line.startswith(("# ref ", "# vinex-rule §"))


def dangling(path, waiting):
    return [f"{path}:{r}: a reference must be followed by its declaration" for r, _, _ in waiting]


def vx_files(target):
    import os

    if os.path.isdir(target):
        # The files directly in it, as tests/builtins.rs reads them.
        names = sorted(x for x in os.listdir(target) if x.endswith(".vx"))
        return [os.path.join(target, x) for x in names if os.path.isfile(os.path.join(target, x))]
    return [target]


def check(targets):
    failures = []
    count = 0
    for target in targets:
        for path in vx_files(target):
            count += 1
            failures.extend(check_file(path))
    for f in failures:
        print(f)
    if count == 0:
        print("no .vx file found", file=sys.stderr)
        return 1
    return 1 if failures else 0


def main(argv):
    if len(argv) >= 2 and argv[0] == "--check":
        return check(argv[1:])
    if len(argv) == 1:
        try:
            print(show(compute(argv[0])))
        except VxError as e:
            print(f"!{e.code}")
        except Unsupported as e:
            print(f"unsupported expression: {e}", file=sys.stderr)
            return 1
        return 0
    print("usage: oracle.py '<expr>' | oracle.py --check <file-or-dir>...", file=sys.stderr)
    return 2


def run(argv):
    """`main`, with no traceback ever: an unexpected failure is one line."""
    # Values can have more digits than Python 3.11+ converts by default.
    if hasattr(sys, "set_int_max_str_digits"):
        sys.set_int_max_str_digits(0)
    # UTF-8 and "\n" whatever the locale or platform (Windows: cp1252, "\r\n").
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", newline="\n")
    try:
        return main(argv)
    except RecursionError:
        print("unsupported expression: nested too deeply", file=sys.stderr)
    except Exception as e:  # noqa: BLE001 - reported, not raised
        print(f"oracle error: {type(e).__name__}: {e}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(run(sys.argv[1:]))
