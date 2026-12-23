# SPDX-License-Identifier: MIT
extends Node3D
# 每一步开一样东西，画 40 帧，存一张图：-- <出图文件夹> [只跑哪一步]
var steps := ["plain", "shadow", "lights", "ssao", "ssil", "ssr", "glow", "fog", "volumetric", "sdfgi", "dof", "msaa", "taa", "fsr2", "particles", "transparent", "decal", "texture", "multimesh", "subsurface", "bake", "gi_field", "gi_probes", "gi_ambient", "gi_occlusion"]
var env := Environment.new()
var cam := Camera3D.new()
var sun := DirectionalLight3D.new()
var out := ""
var only := ""
var extra: Array = []

func box(at: Vector3, size: Vector3, color: Color, metal := 0.0, rough := 0.6) -> MeshInstance3D:
	var m := MeshInstance3D.new()
	var b := BoxMesh.new()
	b.size = size
	var mat := StandardMaterial3D.new()
	mat.albedo_color = color
	mat.metallic = metal
	mat.roughness = rough
	b.material = mat
	m.mesh = b
	m.position = at
	add_child(m)
	return m

func _ready() -> void:
	var args := OS.get_cmdline_user_args()
	out = args[0] if args.size() > 0 else "user://"
	only = args[1] if args.size() > 1 else ""
	print("驱动 ", RenderingServer.get_video_adapter_name(), " | ", RenderingServer.get_video_adapter_api_version(), " | ", RenderingServer.get_current_rendering_driver_name(), " | ", RenderingServer.get_current_rendering_method())
	var sky := Sky.new()
	sky.sky_material = ProceduralSkyMaterial.new()
	env.background_mode = Environment.BG_SKY
	env.sky = sky
	env.ambient_light_source = Environment.AMBIENT_SOURCE_SKY
	env.tonemap_mode = Environment.TONE_MAPPER_FILMIC
	var we := WorldEnvironment.new()
	we.environment = env
	add_child(we)
	cam.position = Vector3(0, 3.2, 7.5)
	cam.rotation_degrees = Vector3(-18, 0, 0)
	add_child(cam)
	sun.rotation_degrees = Vector3(-50, 35, 0)
	add_child(sun)
	box(Vector3(0, -0.5, 0), Vector3(16, 1, 16), Color(0.6, 0.6, 0.62), 0.1, 0.25)
	for i in 5:
		box(Vector3(i * 1.7 - 3.4, 0.6, -1.5), Vector3(1, 1.2, 1), Color.from_hsv(i / 5.0, 0.7, 0.9), i / 4.0, 0.15 + i * 0.18).rotation_degrees.y = i * 17
	for i in 5:
		var s := MeshInstance3D.new()
		var sm := SphereMesh.new()
		sm.radius = 0.5
		sm.height = 1.0
		var mat := StandardMaterial3D.new()
		mat.albedo_color = Color.from_hsv(0.1 + i / 6.0, 0.5, 0.9)
		mat.metallic = 1.0 - i / 4.0
		mat.roughness = i / 4.0
		sm.material = mat
		s.mesh = sm
		s.position = Vector3(i * 1.5 - 3.0, 0.5, 1.2)
		add_child(s)
	run()

func turn(step: String, on: bool) -> void:
	match step:
		"shadow": sun.shadow_enabled = on
		"lights":
			if on:
				for i in 24:
					var l: Light3D = OmniLight3D.new() if i % 3 else SpotLight3D.new()
					l.position = Vector3(sin(i * 1.1) * 5, 1.4, cos(i * 1.7) * 3.5)
					l.light_color = Color.from_hsv(i / 24.0, 0.9, 1)
					l.light_energy = 2.0
					l.shadow_enabled = i % 4 == 0
					if l is SpotLight3D: l.rotation_degrees.x = -90
					add_child(l)
					extra.append(l)
		"ssao": env.ssao_enabled = on
		"ssil": env.ssil_enabled = on
		"ssr": env.ssr_enabled = on
		"glow":
			env.glow_enabled = on
			env.glow_bloom = 0.4 if on else 0.0
		"fog":
			env.fog_enabled = on
			env.fog_density = 0.05
		"volumetric":
			env.volumetric_fog_enabled = on
			sun.shadow_enabled = on
		"sdfgi": env.sdfgi_enabled = on
		"gi_field", "gi_probes", "gi_ambient", "gi_occlusion": # 引擎自己把中间结果画出来：距离场和格子里的光、探针、间接光、带遮挡
			env.sdfgi_enabled = on
			env.sdfgi_use_occlusion = on and step == "gi_occlusion"
			var ways := {"gi_field": Viewport.DEBUG_DRAW_SDFGI, "gi_probes": Viewport.DEBUG_DRAW_SDFGI_PROBES, "gi_ambient": Viewport.DEBUG_DRAW_GI_BUFFER}
			get_viewport().debug_draw = ways.get(step, Viewport.DEBUG_DRAW_DISABLED) if on else Viewport.DEBUG_DRAW_DISABLED
		"dof":
			var a := CameraAttributesPractical.new()
			a.dof_blur_far_enabled = true
			a.dof_blur_far_distance = 8.0
			a.dof_blur_amount = 0.2
			cam.attributes = a if on else null
		"msaa": get_viewport().msaa_3d = Viewport.MSAA_4X if on else Viewport.MSAA_DISABLED
		"taa": get_viewport().use_taa = on
		"fsr2":
			get_viewport().scaling_3d_mode = Viewport.SCALING_3D_MODE_FSR2 if on else Viewport.SCALING_3D_MODE_BILINEAR
			get_viewport().scaling_3d_scale = 0.67 if on else 1.0
		"particles":
			if on:
				var p := GPUParticles3D.new()
				var pm := ParticleProcessMaterial.new()
				pm.emission_shape = ParticleProcessMaterial.EMISSION_SHAPE_BOX
				pm.emission_box_extents = Vector3(4, 0.2, 2)
				pm.gravity = Vector3(0, 0.6, 0)
				pm.color = Color(1, 0.6, 0.2)
				p.process_material = pm
				p.amount = 2000
				p.lifetime = 3.0
				p.use_fixed_seed = true
				p.seed = 7
				var q := QuadMesh.new()
				q.size = Vector2(0.06, 0.06)
				var qm := StandardMaterial3D.new()
				qm.vertex_color_use_as_albedo = true
				qm.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
				q.material = qm
				p.draw_pass_1 = q
				add_child(p)
				extra.append(p)
		"transparent":
			if on:
				for i in 4:
					var g := box(Vector3(i * 1.2 - 1.8, 1.2, 3 + i * 0.4), Vector3(1.6, 1.6, 0.1), Color(0.3 + i * 0.2, 0.5, 1 - i * 0.2, 0.4))
					var gm: StandardMaterial3D = (g.mesh as BoxMesh).material
					gm.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
					gm.refraction_enabled = i == 2
					extra.append(g)
		"decal":
			if on:
				var d := Decal.new()
				d.size = Vector3(5, 4, 5)
				d.position = Vector3(0, 0.5, 0)
				d.texture_albedo = checker(128)
				d.modulate = Color(1, 0.4, 0.4, 0.8)
				add_child(d)
				extra.append(d)
		"texture":
			if on:
				var t := box(Vector3(0, 0.05, 3.5), Vector3(14, 0.1, 4), Color.WHITE)
				var tm: StandardMaterial3D = (t.mesh as BoxMesh).material
				tm.albedo_texture = checker(256)
				tm.uv1_scale = Vector3(12, 8, 1)
				tm.texture_filter = BaseMaterial3D.TEXTURE_FILTER_LINEAR_WITH_MIPMAPS_ANISOTROPIC
				extra.append(t)
		"multimesh":
			if on:
				var mm := MultiMesh.new()
				mm.transform_format = MultiMesh.TRANSFORM_3D
				mm.use_colors = true
				mm.mesh = BoxMesh.new()
				var vm := StandardMaterial3D.new()
				vm.vertex_color_use_as_albedo = true
				mm.mesh.material = vm
				mm.instance_count = 4000
				for i in 4000:
					mm.set_instance_transform(i, Transform3D(Basis().scaled(Vector3.ONE * 0.08), Vector3((i % 80) * 0.15 - 6, 0.1 + (i / 80) * 0.09, -4)))
					mm.set_instance_color(i, Color.from_hsv(fmod(i * 0.013, 1.0), 0.8, 1))
				var mi := MultiMeshInstance3D.new()
				mi.multimesh = mm
				add_child(mi)
				extra.append(mi)
		"subsurface":
			if on:
				var sb := box(Vector3(0, 1.0, 3.2), Vector3(1.4, 1.4, 1.4), Color(0.9, 0.6, 0.5))
				var bm: StandardMaterial3D = (sb.mesh as BoxMesh).material
				bm.subsurf_scatter_enabled = true
				bm.subsurf_scatter_strength = 0.8
				bm.normal_enabled = true
				bm.clearcoat_enabled = true
				bm.rim_enabled = true
				extra.append(sb)
	if not on:
		for e in extra: e.queue_free()
		extra.clear()

func checker(n: int) -> ImageTexture:
	var im := Image.create(n, n, false, Image.FORMAT_RGBA8)
	for y in n:
		for x in n:
			im.set_pixel(x, y, Color(x / float(n), y / float(n), 0.3) if (x / 16 + y / 16) % 2 else Color(0.95, 0.95, 0.9))
	im.generate_mipmaps()
	return ImageTexture.create_from_image(im)

func run() -> void:
	for step in steps:
		if only != "" and not only.split(",").has(step): continue
		turn(step, true)
		var began := Time.get_ticks_msec()
		for i in 40: await RenderingServer.frame_post_draw
		var im := get_viewport().get_texture().get_image()
		im.save_png(out + "/" + step + ".png")
		if step == "bake":
			for one in [false, true]:
				var b := RenderingServer.sky_bake_panorama(env.sky.get_rid(), 1.0, one, Vector2i(512, 256))
				if b:
					print("烤 ", one, " ", b.get_pixel(256, 40), " ", b.get_pixel(256, 128), " ", b.get_pixel(256, 220))
					b.convert(Image.FORMAT_RGB8)
					b.save_png(out + "/bake-" + str(one) + ".png")
		print("步 ", step, " ", Time.get_ticks_msec() - began, " 毫秒 40 帧")
		turn(step, false)
		for i in 3: await RenderingServer.frame_post_draw
	print("做完")
	get_tree().quit()
