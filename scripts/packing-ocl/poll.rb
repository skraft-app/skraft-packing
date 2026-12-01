# Advances the packing start.rb started; once it is done, writes to __OUT__ the input OpenCutList
# gave PackingSolver and what came of it: the bins of each type used, in the input's order
# (scripts/packing-ocl.sh).
job = $skraft_job
job[:packing] = job[:worker].run(:advance) if job[:packing].running
packing = job[:packing]
if packing.running
  { running: true, seconds: (Time.now - job[:t0]).round(1) }
elsif job[:input].nil? || packing.solution.nil?
  { running: false, errors: packing.errors, written: false }
else
  summary = packing.solution.summary.def
  defs = job[:worker].instance_variable_get(:@bin_type_defs)
  per_type = Array.new(defs.length, 0)
  summary.bin_type_stats_defs.each do |stats|
    index = defs.index(stats.bin_type_def)
    per_type[index] += stats.count if index && stats.used
  end
  ocl = {
    bins_per_type: per_type,
    seconds: summary.time,
    unplaced_items: summary.total_unused_item_count,
    leftovers_to_keep: summary.number_of_leftovers_to_keep,
  }
  File.write('__OUT__', JSON.pretty_generate({ input: JSON.parse(job[:input]), ocl: ocl }))
  { running: false, errors: packing.errors, written: true, ocl: ocl }
end
