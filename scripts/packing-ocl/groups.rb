# Generates the open model's cut list with the model's own settings and lists its groups of
# sheet goods and dimensional lumber, or its sheet goods only (`--rectangle`): OpenCutList's
# packing problems (scripts/packing-ocl.sh).
ocl = Ladb::OpenCutList
settings = ocl::HashUtils.symbolize_keys(ocl::PLUGIN.get_model_preset('cutlist_options'))
keys = ocl::CutlistGenerateWorker.instance_method(:initialize).parameters.map { |_, k| k }
$skraft_cutlist = ocl::CutlistGenerateWorker.new(**settings.select { |k, _| keys.include?(k) }).run
types = [ ocl::MaterialAttributes::TYPE_SHEET_GOOD ]
types << ocl::MaterialAttributes::TYPE_DIMENSIONAL unless __SHEETS_ONLY__
{
  model: Digest::MD5.hexdigest(Sketchup.active_model.path.to_s)[0, 8],
  groups: $skraft_cutlist.groups.select { |g| types.include?(g.def.material_attributes.type) }.map(&:id),
}
