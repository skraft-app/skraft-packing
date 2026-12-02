# Starts OpenCutList's packing of one cut list group (__GROUP__) as its estimate does, with the
# model's packing settings for that material, OpenCutList writing the input it gives
# PackingSolver; the worker waits in $skraft_job for poll.rb (scripts/packing-ocl.sh).
ocl = Ladb::OpenCutList
require File.join(File.dirname($LOADED_FEATURES.find { |f| f.end_with?('cutlist_generate_worker.rb') }), 'cutlist_packing_worker')
cutlist = $skraft_cutlist
group = cutlist.groups.find { |g| g.id == '__GROUP__' }
ma = group.def.material_attributes
settings = ocl::HashUtils.symbolize_keys(ocl::PLUGIN.get_model_preset('cutlist_packing_options', group.id))
settings[:part_ids] = group.parts.map(&:id)
settings[:verbosity_level] = 0
separator = ocl::DimensionUtils::LIST_SEPARATOR
# The stock sizes, as OpenCutList's estimate picks them.
if ma.type == ocl::MaterialAttributes::TYPE_DIMENSIONAL
  std = ocl::DimensionUtils.d_to_ifloats(ma.std_lengths).split(separator)
  mine = ocl::DimensionUtils.d_to_ifloats(settings[:std_bin_1d_sizes]).split(separator)
  settings[:std_bin_1d_sizes] = (std & mine).join(separator) if settings[:std_bin_1d_sizes].to_s.strip != '0'
  settings[:std_bin_1d_sizes] = std[0].to_s if settings[:std_bin_1d_sizes].to_s.strip.empty? && !std.empty?
  settings[:problem_type] = ocl::Fiddle::Packy::PROBLEM_TYPE_ONEDIMENSIONAL
else
  std = ocl::DimensionUtils.dxd_to_ifloats(ma.std_sizes).split(separator)
  mine = ocl::DimensionUtils.dxd_to_ifloats(settings[:std_bin_2d_sizes]).split(separator)
  settings[:std_bin_2d_sizes] = (std & mine).join(separator) if settings[:std_bin_2d_sizes].to_s.strip.match(/^0+\s*x\s*0+$/).nil?
  settings[:std_bin_2d_sizes] = std[0].to_s if settings[:std_bin_2d_sizes].to_s.strip.empty? && !std.empty?
  # A problem type forced by the harvest (`--rectangle`), else the model's own.
  problem = '__PROBLEM__'
  settings[:problem_type] = problem unless problem.empty?
end
keys = ocl::CutlistPackingWorker.instance_method(:initialize).parameters.map { |_, k| k }
settings = settings.select { |k, _| keys.include?(k) }
settings[:write_input] = true
input_path = File.join(ocl::Fiddle::Packy.lib_dir, 'input.json')
File.delete(input_path) if File.exist?(input_path)
worker = ocl::CutlistPackingWorker.new(cutlist, **settings)
packing = worker.run
input = File.exist?(input_path) ? File.read(input_path) : nil
File.delete(input_path) if File.exist?(input_path)
$skraft_job = { worker: worker, packing: packing, input: input, t0: Time.now }
{ running: packing.running, errors: packing.errors, input: !input.nil? }
