"""Synthetic estimator modules. Text only; never imported as applications."""

# Three policy decisions per estimator, one issue for each. Rotate how the
# issue identifies the location: API, product vocabulary, report key.
DOMAINS = {
    'postage': ('packages, grams', [
        ('weight_fee', 'packages * (grams // 100)', 'Weight fee in cents for identical packages.',
         'In weight_fee, charge each package for every started 100 grams, one cent per block.', lambda n,g: n*((g+99)//100)),
        ('handling_fee', 'packages * 2 + 5', 'Handling fee including dispatch.',
         'Postage handling should cost two cents per package with a minimum of five cents, not an extra five.', lambda n,g: max(5,2*n)),
        ('bulk_rate', 'packages > 10', 'Whether the shipment qualifies for bulk postage.',
         'The postage report bulk_rate flag should include shipments of exactly ten packages as well as larger ones.', lambda n,g: n>=10),
    ]),
    'parking': ('minutes, permits', [
        ('billable_time', 'minutes - 15', 'Paid parking time after grace period.',
         'Parking time should never appear negative. Deduct the first fifteen free minutes only.', lambda m,p: max(0,m-15)),
        ('permit_discount', 'permits * 3', 'Permit discount in cents.',
         'On the parking report, permit_discount is three cents per permit but cannot exceed twelve cents.', lambda m,p: min(12,p*3)),
        ('overnight_rate', 'minutes >= 720', 'Whether to switch to overnight parking.',
         'overnight_rate must only apply after 720 minutes, not at exactly 720.', lambda m,p: m>720),
    ]),
    'hosting': ('instances, hours', [
        ('compute_fee', 'instances * 4 + hours', 'Compute fee in cents for the reservation.',
         'The hosting report compute_fee must bill each instance at four cents per hour.', lambda n,h: 4*n*h),
        ('support_fee', 'hours // 24', 'Support fee charged per day.',
         'support_fee should include a final partial day. Charge one cent per started 24 hours.', lambda n,h: (h+23)//24),
        ('reserved_rate', 'instances >= 4 or hours >= 24', 'Eligibility for reserved hosting.',
         'Reserved hosting requires both at least four instances and at least 24 hours.', lambda n,h: n>=4 and h>=24),
    ]),
    'theater': ('adults, students', [
        ('ticket_cost', 'adults * 8 + students * 8', 'Ticket subtotal before group discounts.',
         'ticket_cost charges full price to students. Adults cost eight credits and students pay half that.', lambda a,s: 8*a+4*s),
        ('group_rate', 'adults >= 12', 'Eligibility for the theater group rate.',
         'Count students as well as adults toward the theater group minimum of twelve people.', lambda a,s: a+s>=12),
        ('empty_seats', '100 - adults + students', 'Empty seats in the theater.',
         'The theater report empty_seats should subtract both ticket counts from 100, preserving negatives for overbooking.', lambda a,s: 100-a-s),
    ]),
}


def fixture():
    files, tickets, checks = {}, [], []
    for domain, (args, rules) in DOMAINS.items():
        path = domain+'.py'
        a, b = args.split(', ')
        src = f'''"""Build and validate a {domain} estimate from request data."""
from dataclasses import dataclass


@dataclass(frozen=True)
class Request:
    {a}: int
    {b}: int

    @classmethod
    def parse(cls, data):
        values = []
        for key in ('{a}', '{b}'):
            value = data[key]
            if type(value) is not int or value < 0:
                raise ValueError(f'Invalid {{key}}: {{value}}')
            values.append(value)
        return cls(*values)
'''
        fields = []
        for name, expr, doc, issue, oracle in rules:
            i = len(tickets)
            tickets.append(dict(id=i, issue=issue, target=path, function=name,
                                style=['api','symptom','report'][(i+i//3)%3]))
            checks.append((args, oracle))
            fields.append(f"        '{name}': {name}({args}),")
            src += f'''

def {name}({args}):
    """{doc}"""
    return {expr}
'''
        src += f'''

def estimate_{domain}(data):
    request = Request.parse(data)
    {a} = request.{a}
    {b} = request.{b}
    return {{
{chr(10).join(fields)}
    }}


def estimate_batch(requests):
    """Preserve input order and annotate errors with their request index."""
    estimates = []
    for index, data in enumerate(requests):
        try:
            estimates.append(estimate_{domain}(data))
        except (KeyError, ValueError) as error:
            raise ValueError(f'Invalid {domain} request {{index}}') from error
    return estimates
'''
        files[path] = src
    return files, tickets, checks
