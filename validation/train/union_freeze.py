"""Refit the single preregistered treatment after the engineering screen."""
from union_fit import argparse, sha256, Path, json, np, fit, load, torch


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for key in ('root','out'):
        p.add_argument(key,type=Path)
    args = p.parse_args()
    torch.set_num_threads(4)
    torch.use_deterministic_algorithms(True)
    ref = json.loads(Path('union/screen.json').read_bytes())['digests']
    for i in range(23):
        if sha256((args.root/f'{i}.data').read_bytes()).hexdigest()!=ref[str(i)]:
            raise ValueError('union drift')
    model = fit(load(args,range(23)))
    with args.out.open('xb') as f:
        np.savez(f,**{k:v.numpy() for k,v in model.state_dict().items()})


if __name__=='__main__':
    main()
