"""Local synthetic Python service tickets. Only ticket text and retrieved files go to the LLM."""

# API, ticket, arguments, current return, trusted oracle, parallel service
CASES = [
    ('ParcelDesk.quote', 'Charge 6 credits per parcel plus one flat 4-credit handling fee.',
     'parcels', '6 * (parcels + 4)', lambda n: 6*n + 4, 'FreightDesk'),
    ('RoomLedger.remaining', 'Show available seats after reservations, never a negative count.',
     'capacity, booked', 'capacity - booked', lambda c, b: max(0, c-b), 'RoomForecast'),
    ('BrewQueue.batches', 'Each batch serves 8 cups. Include a final partial batch when needed.',
     'cups', 'cups // 8', lambda n: (n+7)//8, 'BrewArchive'),
    ('FerryGate.admit', 'Allow boarding when the requested party fits, including an exact fit.',
     'party, seats', 'party < seats', lambda p, s: p <= s, 'FerryWaitlist'),
    ('LampMeter.charge', 'Bill 3 credits per hour after the first two free hours. No refunds.',
     'hours', 'hours * 3', lambda h: max(0, h-2)*3, 'LampRental'),
    ('TrackClock.next_slot', 'Advance the slot index by one and wrap 23 back to 0; inputs are 0 through 23.',
     'slot', 'slot + 1', lambda i: (i+1)%24, 'TrackPreview'),
    ('SupplyBin.reorder', 'Order only when stock is strictly below the threshold, not at equality.',
     'stock, threshold', 'stock <= threshold', lambda s, t: s < t, 'SupplyProjection'),
    ('CafeRewards.credit', 'Grant one point per full 5 credits spent, with a maximum of 20 points.',
     'spent', 'spent // 5', lambda s: min(20, s//5), 'CafeWallet'),
    ('ArchivePool.remaining', 'Subtract both committed and pending bytes from 1000. Keep negative balances.',
     'committed, pending', '1000 - committed + pending', lambda c, p: 1000-c-p, 'ArchiveMirror'),
    ('BikeDock.quote', 'Each bike costs 7 per day. Multiply by both days and bike count.',
     'bikes, days', '7 * bikes + days', lambda b, d: 7*b*d, 'BikeTrailer'),
    ('GardenPump.duration', 'Return the larger of the two zone runtimes because both zones run concurrently.',
     'east, west', 'east + west', max, 'GardenTimer'),
    ('StageDoor.admit', 'Allow ages 12 through 17 inclusive and no other ages.',
     'age', 'age >= 12', lambda a: 12 <= a <= 17, 'StageLobby'),
    ('ParcelLocker.charge', 'Bill an integer 10 percent of value rounded down, at least 2 credits.',
     'value', 'value // 10', lambda v: max(2, v//10), 'ParcelVault'),
    ('PrintRoom.batches', 'Each pack has 50 sheets. Report leftover sheets, not complete packs.',
     'sheets', 'sheets // 50', lambda n: n%50, 'PrintStudio'),
    ('KayakClub.credit', 'Give double points for weekend trips and single points for weekday trips.',
     'weekday, weekend', 'weekday * 2 + weekend', lambda a, b: a+2*b, 'KayakLeague'),
]


def fixture():
    files, tickets = {}, []
    for i, (api, text, args, current, _, other) in enumerate(CASES):
        owner, method = api.split('.')
        primary = f'class {owner}:\n    def {method}(self, {args}):\n        return {current}\n'
        parallel = f'class {other}:\n    def {method}(self, {args}):\n        return {args.split(",")[0]}\n'
        wrapper = (f'class {owner}View:\n    def {method}(self, service, {args}):\n'
                   f'        """Display {api} without changes."""\n        return service.{method}({args})\n')
        event = (f'def log_{method}(logger, result):\n    logger.info("{api} completed")\n'
                 '    return result\n')
        for j, src in enumerate((primary, parallel, wrapper, event)):
            path = f'unit{(17*(4*i+j)+29) % (4*len(CASES)):02}.py'
            files[path] = src
            if not j:
                tickets.append(dict(id=i, issue=f'{api}() is wrong. {text}', target=path))
    assert len(files) == len(tickets)*4
    return files, tickets
