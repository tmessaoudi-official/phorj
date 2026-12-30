# The rules of the speed ratchet (scripts/microbench-ratchet.sh reads them; the reasons are written there).
# A ratio is php_ns / vm_ns: above 1.0 phorj is the faster one. "worst" and "best" are the lowest and the highest of the runs.

def LOSES: 1.0;       # best below it: the bench loses
def WINS: 1.05;       # worst at or above it: the bench wins for sure (5 % is what the PHP side alone moves)
def DEEPER: 0.85;     # an owed bench whose best is below this share of its floor got slower
def RAISE: 1.15;      # a floor rises when the worst run is this much above it
def FIRST: 1.3;       # a bench with no measurement of its own yet is run three times below this; a hash that was "filled" in is none

def ratio: type == "number" and . > 0 and . < 1e9;
def min1: if . > 1.0 then 1.0 else . end;

# The file as it was before 2026-12-30 has one ratio for a bench, no hash and no floor.
def features: .features | map_values({worst: (.worst // .ratio), best: (.best // .ratio), pair: (.pair // null), measured: (.filled != true)});
def floors: (._owed // {}) | map_values(.floor // .ratio);
def excused: ._excused // [];
# An excuse is "DEC-1 bench 0.8": the row, the bench it lets in and the ratio the developer allowed. A row counts once, whatever its ratio says later.
def row_of: split(" ")[:2];
def bench_of: split(" ")[1];
def allowed: split(" ")[2] | tonumber;
# The floor of an excused bench is its worst run, but one bad run never takes it below what the rows in $new allow. The noise is not taken off
# here: every later comparison with the floor does that.
def excused_floor($new; $b; $worst): ([$new[] | select(bench_of == $b) | allowed] | min) as $a | [$worst, $a] | max | min1;
def unused($old; $marked): [$old | excused[] | row_of] as $used | [$marked[] | select(row_of as $r | $used | any(. == $r) | not)];

def excuses($marked; $pairs): . as $old | unused($old; $marked)[]
  | bench_of as $b | "  \(.)\(if $old.features[$b] == null and $pairs[$b] == null then " (no such bench)" else "" end)";

# What makes the old file unusable (a setup error), and what makes the new one no record of a measurement.
def old_faults:
  if (.features | type) != "object" or (.features | length) == 0 then "no benches in it"
  elif ((._owed // {}) | type) != "object" then "_owed is no object"
  elif ([.features[], (._owed // {})[]] | any(type != "object")) then "an entry is no object"
  else (features | to_entries[] | select((.value.worst | ratio | not) or (.value.best | ratio | not)) | "\(.key): its ratio is no plain number"),
       (floors | to_entries[] | select(.value | ratio | not) | "\(.key): its floor is no plain number") end;
def new_faults:
  if (.features | type) != "object" or (.features | length) == 0 then "no benches in it"
  elif (._owed | type) != "object" or (._excused | type) != "array" then "_owed or _excused is missing"
  elif ([.features[], ._owed[]] | any(type != "object")) then "an entry is no object"
  elif (._excused | any(type != "string")) then "_excused holds something else than text"
  else (.features | to_entries[] | select((.value.worst | ratio | not) or (.value.best | ratio | not) or .value.worst > .value.best)
         | "\(.key): its worst or best is malformed"),
       (._owed | to_entries[] | select(.value.floor | ratio | not) | "\(.key): its floor is no plain number"),
       (.features as $f | ._owed | keys[] | select($f[.] == null) | "\(.): in _owed, but no bench") end;

# Benches to measure twice more: whatever this one run alone would decide.
def suspects($old; $marked; $pairs):
  ($old | features) as $of | ($old | floors) as $ow | ([unused($old; $marked)[] | bench_of]) as $x
  | .[] | .feature as $b | .ratio as $r | $ow[$b] as $f
  | (($of[$b].measured | not) or $of[$b].pair != ($pairs[$b] // "-")) as $fresh
  | select(if ($x | index($b)) then $r < FIRST or $f != null
           elif $f != null then $r < $f * DEEPER or $r > $f * RAISE or $r >= WINS
           else $r < LOSES or ($fresh and $r < FIRST) end)
  | $b;

# The new file out of the runs (a list of runs, each a list of benches).
def record($old; $marked; $pairs; $php; $sources):
  (add | group_by(.feature) | map({key: .[0].feature, value: {worst: (map(.ratio) | min), best: (map(.ratio) | max)}}) | from_entries) as $m
  | ($old | floors) as $ow | unused($old; $marked) as $new | ([$new[] | bench_of]) as $x
  | { _comment: "The speed ratchet (scripts/microbench-ratchet.sh; the rules: scripts/microbench-ratchet.jq). Written by scripts/microbench-leg.sh --verify on the PC and by nothing else: _digest gives an edit by hand away. features: the lowest and the highest ratio php / phorj of the runs, and a hash of the two programs. _owed: the known losses, until they surely win, with the floor each may not fall under; the list only gets shorter. _excused: a register row the developer ruled, the bench it lets in and the ratio he allowed; each row counts once. _sources: a hash of everything that decides the speed (microbench-ratchet.sh sources).",
      _php: $php, _sources: $sources, _excused: (($old | excused) + $new),
      _owed: ($m | with_entries(.key as $b | .value.worst as $w | $ow[$b] as $f
        | if ($x | index($b)) then select($w < WINS and ($f != null or .value.best < LOSES)) | .value = {floor: excused_floor($new; $b; $w)}
          elif $f != null and $w < WINS then .value = {floor: (if $w >= $f * RAISE then $w | min1 else $f end)}
          else empty end)),
      features: ($m | with_entries(.value.pair = $pairs[.key])) };

# One line for each thing that is not allowed. $old is the file on the remote, the input the new one.
def judge($old; $marked; $pairs):
  ($old | features) as $of | ($old | floors) as $ow | .features as $nf | (._owed | map_values(.floor)) as $no
  | (._excused - ($old | excused)) as $new | ([$new[] | bench_of]) as $x
  | def free($b): $x | index($b) != null;
    ($new - unused($old; $marked) | .[] | "\(.): excused, but the register has no such row ruled by the developer, or it was used before"),
    (($old | excused) - ._excused | .[] | "\(.): an excuse that was used is gone from _excused"),
    (($nf | keys) - ($pairs | keys) | .[] | "\(.): measured, but bench/micro has no such pair of programs"),
    (($pairs | keys) - ($nf | keys) | .[] | "\(.): in bench/micro, but not measured"),
    ($nf | to_entries[] | select($pairs[.key] != null and $pairs[.key] != .value.pair) | "\(.key): its programs are not the ones that were measured"),
    (($of | keys) - ($nf | keys) | .[] | select(free(.) | not) | "\(.): was measured before and is gone"),
    ($nf | to_entries[] | .key as $b | .value as $v | $no[$b] as $f
      | if $f == null then
          (select($v.best < LOSES) | "\($b): loses to PHP (\($v.best) in its best run) and is no known loss"),
          (select($v.best >= LOSES and $v.worst < WINS and $ow[$b] != null)
            | "\($b): left _owed, but does not surely win (\($v.worst) in its worst run, \(WINS) is needed)")
        else
          (select($ow[$b] == null and (free($b) and $v.best < LOSES | not)) | "\($b): new in _owed; the list only gets shorter"),
          (select($ow[$b] != null and $f < $ow[$b] and (free($b) | not)) | "\($b): its floor went down from \($ow[$b]) to \($f)"),
          (select(free($b)) | excused_floor($new; $b; $v.worst) as $e | select($f != $e) | "\($b): excused, so its floor must be \($e), not \($f)"),
          (select(free($b)) | ([$new[] | select(bench_of == $b) | allowed] | min) as $a | select($v.best < $a * DEEPER)
            | "\($b): \($v.best) in its best run, the ruling allows \($a)"),
          (select($v.best < $f * DEEPER) | "\($b): a known loss got worse: \($v.best) in its best run, its floor is \($f)"),
          (select($v.worst >= WINS) | "\($b): surely wins (\($v.worst) in its worst run), so it must leave _owed")
        end),
    ($nf | to_entries[] | .key as $b | select($of[$b].pair != null and $of[$b].pair != .value.pair and $ow[$b] != null and (free($b) | not))
      | "\($b): the programs of a known loss changed, which could hide it");

# Not refused, but said: a bench made easier in the same change could hide a loss.
def changed($old): ($old | features) as $of | .features | to_entries[]
  | select($of[.key].pair != null and $of[.key].pair != .value.pair) | "  note \(.key): its programs changed, so its ratio is not comparable with the one before";

def summary:
  .features as $f | ._owed as $o | ($f | to_entries) as $e
  | ($e | map(select(.value.worst >= WINS))) as $w | ($e | map(select(.value.best < LOSES))) as $l
  | "\($e | length) benches: \($w | length) win, \(($e | length) - ($w | length) - ($l | length)) level with PHP, \($l | length) lose; \($o | length) in the list of known losses",
    ($e | map(select(.value.worst < WINS)) | sort_by(.value.worst)[]
      | "  \(if .value.best < LOSES then "loss " else "level" end) \(.key): \(.value.worst) to \(.value.best)\(if $o[.key] then ", floor \($o[.key].floor)" else "" end)");
