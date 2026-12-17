// Test-only 26.3 Level backed by one LevelChunk. No ServerLevel or networking.
// The one air-to-water write runs through the stock Level and LevelChunk methods.
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.function.BooleanSupplier;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.TickRateManager;
import net.minecraft.world.attribute.EnvironmentAttributeSystem;
import net.minecraft.world.clock.ClockManager;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.crafting.RecipeAccess;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.ExplosionDamageCalculator;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.ChunkSource;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.redstone.ExperimentalRedstoneUtils;
import net.minecraft.world.level.redstone.Orientation;
import net.minecraft.world.level.saveddata.maps.MapId;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.level.storage.WritableLevelData;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.scores.Scoreboard;
import net.minecraft.world.ticks.LevelChunkTicks;
import net.minecraft.world.ticks.LevelTicks;
import net.minecraft.world.ticks.SavedTick;
import net.minecraft.world.ticks.TickPriority;

@SuppressWarnings({"unchecked", "rawtypes"})
final class PocketLevel extends Level {
    private static final long TIME = 731L;
    private final Set<BlockPos> cells = new HashSet<>();
    private final LevelTicks<Fluid> fluids = new LevelTicks<>(k -> true);
    private final LevelTicks<Block> blocks = new LevelTicks<>(k -> true);
    private final LevelChunk chunk;
    private final ChunkSource source;
    private final BlockPos target;
    final List<List<Object>> events = new ArrayList<>();
    int writes;

    private static UnsupportedOperationException unexpected() {
        return new UnsupportedOperationException("Outside single-pocket replay");
    }

    private static WritableLevelData metadata() {
        return (WritableLevelData) Proxy.newProxyInstance(PocketLevel.class.getClassLoader(),
                new Class<?>[]{WritableLevelData.class}, (proxy, method, args) -> {
                    throw new UnsupportedOperationException(method.toString());
                });
    }

    PocketLevel(RegistryAccess.Frozen access, int[][] input, BlockPos target, boolean prior) {
        super(metadata(), Level.OVERWORLD, access, access.lookupOrThrow(Registries.DIMENSION_TYPE)
                .getOrThrow(BuiltinDimensionTypes.OVERWORLD), false, false, 0L, 64);
        this.target = target;
        var at = ChunkPos.containing(target);
        source = new ChunkSource() {
            final LevelLightEngine light = new LevelLightEngine(this, true, true);
            @Override public LevelChunk getChunk(int x, int z, ChunkStatus status, boolean load) {
                if (x != at.x() || z != at.z()) throw unexpected();
                return chunk;
            }
            @Override public LevelLightEngine getLightEngine() { return light; }
            @Override public BlockGetter getLevel() { return PocketLevel.this; }
            @Override public int getLoadedChunksCount() { return 1; }
            @Override public String gatherStats() { throw unexpected(); }
            @Override public void tick(BooleanSupplier ok, boolean spawn) { throw unexpected(); }
        };
        var pending = new ArrayList<SavedTick<Fluid>>();
        if (prior) pending.add(new SavedTick<>(net.minecraft.world.level.material.Fluids.FLOWING_WATER,
                target, 11, TickPriority.HIGH));
        var fluidQueue = new LevelChunkTicks<>(pending);
        var blockQueue = new LevelChunkTicks<Block>();
        chunk = new LevelChunk(this, at, net.minecraft.world.level.chunk.UpgradeData.EMPTY,
                blockQueue, fluidQueue, 0L, null, null, null);
        fluids.addContainer(at, fluidQueue);
        blocks.addContainer(at, blockQueue);
        for (var row : input) {
            var pos = new BlockPos(row[0], row[1], row[2]);
            var state = Block.stateById(row[3]);
            if (!ChunkPos.containing(pos).equals(at) || Block.getId(state) != row[3]
                    || !cells.add(pos) || !isInValidBounds(pos)) throw unexpected();
            chunk.getSection(chunk.getSectionIndex(pos.getY())).setBlockState(
                    pos.getX() & 15, pos.getY() & 15, pos.getZ() & 15, state);
        }
        Heightmap.primeHeightmaps(chunk, ChunkStatus.FULL.heightmapsAfter());
    }

    void event(String kind, BlockPos p, Object... data) {
        var row = new ArrayList<Object>(List.of(kind, p.getX(), p.getY(), p.getZ()));
        row.addAll(List.of(data));
        events.add(row);
    }

    @Override public BlockState getBlockState(BlockPos pos) {
        if (!cells.contains(pos)) throw new IllegalStateException("Missing " + pos);
        var value = super.getBlockState(pos);
        event("read", pos, Block.getId(value));
        return value;
    }

    @Override public FluidState getFluidState(BlockPos pos) {
        if (!cells.contains(pos)) throw new IllegalStateException("Missing " + pos);
        var value = super.getFluidState(pos);
        event("fluid", pos, BuiltInRegistries.FLUID.getKey(value.getType()).toString());
        return value;
    }

    @Override public boolean setBlock(BlockPos pos, BlockState state, int flags, int limit) {
        if (flags == 2 && limit == 512 && cells.contains(pos) && writes == 1
                && state == Blocks.WATER.defaultBlockState() && state == super.getBlockState(pos)) {
            event("attempt", pos, Block.getId(state), flags, limit);
            if (super.setBlock(pos, state, flags, limit)) throw unexpected();
            return false;
        }
        if (!pos.equals(target) || writes++ != 0 || !super.getBlockState(pos).is(Blocks.AIR)
                || !state.is(Blocks.WATER) || flags != 3 || limit != 512) throw unexpected();
        event("write", pos, Block.getId(state), flags, limit);
        return super.setBlock(pos, state, flags, limit);
    }

    // Level's two-argument method is empty. Exercise the normal stock
    // collecting updater with nonexperimental redstone and no skipped side.
    @Override public void updateNeighborsAt(BlockPos pos, Block old) {
        updateNeighborsAt(pos, old, ExperimentalRedstoneUtils.initialOrientation(this, null, null));
    }

    @Override public void updateNeighborsAt(BlockPos pos, Block old, Orientation orientation) {
        if (!pos.equals(target) || old != Blocks.AIR) throw unexpected();
        event("notify", pos);
        neighborUpdater.updateNeighborsAtExceptFromFacing(pos, old, null, orientation);
    }

    @Override public void neighborShapeChanged(Direction face, BlockPos pos, BlockPos from,
                                              BlockState state, int flags, int limit) {
        if (!from.equals(target) || !state.is(Blocks.WATER)) throw unexpected();
        event("shape", pos, face.getName(), flags, limit);
        super.neighborShapeChanged(face, pos, from, state, flags, limit);
    }

    @Override public void scheduleTick(BlockPos pos, Fluid type, int delay) {
        int count = fluids.count();
        String caller = StackWalker.getInstance().walk(frames -> frames
                .filter(f -> f.getClassName().equals(LiquidBlock.class.getName()))
                .map(StackWalker.StackFrame::getMethodName).findFirst().orElseThrow());
        super.scheduleTick(pos, type, delay);
        event("schedule", pos, BuiltInRegistries.FLUID.getKey(type).toString(), delay,
                caller, fluids.count() - count);
    }

    List<List<Object>> packed() {
        if (blocks.count() != 0) throw unexpected();
        var rows = new ArrayList<List<Object>>();
        for (var tick : chunk.getTicksForSerialization(TIME).fluids()) {
            var p = tick.pos();
            rows.add(List.of(BuiltInRegistries.FLUID.getKey(tick.type()).toString(),
                    p.getX(), p.getY(), p.getZ(), tick.delay(), tick.priority().getValue()));
        }
        return rows;
    }

    @Override public ChunkSource getChunkSource() { return source; }
    @Override public long getGameTime() { return TIME; }
    @Override public LevelTicks<Fluid> getFluidTicks() { return fluids; }
    @Override public LevelTicks<Block> getBlockTicks() { return blocks; }

    // Reject any reliance on a player, entity, surrounding world or simulation.
    @Override public void sendBlockUpdated(BlockPos p, BlockState a, BlockState b, int f) { throw unexpected(); }
    @Override public void playSeededSound(Entity e, double x, double y, double z, Holder h,
                                          SoundSource s, float v, float p, long seed) { throw unexpected(); }
    @Override public void playSeededSound(Entity e, Entity at, Holder h, SoundSource s,
                                          float v, float p, long seed) { throw unexpected(); }
    @Override public void explode(Entity e, DamageSource d, ExplosionDamageCalculator c, double x,
            double y, double z, float r, boolean fire, ExplosionInteraction i, ParticleOptions a,
            ParticleOptions b, WeightedList w, Holder h) { throw unexpected(); }
    @Override public String gatherChunkSourceStats() { throw unexpected(); }
    @Override public void setRespawnData(LevelData.RespawnData d) { throw unexpected(); }
    @Override public LevelData.RespawnData getRespawnData() { throw unexpected(); }
    @Override public Entity getEntity(int id) { throw unexpected(); }
    @Override public Collection dragonParts() { throw unexpected(); }
    @Override public TickRateManager tickRateManager() { throw unexpected(); }
    @Override public MapItemSavedData getMapData(MapId id) { throw unexpected(); }
    @Override public void destroyBlockProgress(int id, BlockPos p, int v) { throw unexpected(); }
    @Override public Scoreboard getScoreboard() { throw unexpected(); }
    @Override public RecipeAccess recipeAccess() { throw unexpected(); }
    @Override protected LevelEntityGetter getEntities() { throw unexpected(); }
    @Override public ClockManager clockManager() { throw unexpected(); }
    @Override public EnvironmentAttributeSystem environmentAttributes() { throw unexpected(); }
    @Override public void levelEvent(Entity e, int i, BlockPos p, int d) { throw unexpected(); }
    @Override public void gameEvent(Holder h, Vec3 p, GameEvent.Context c) { throw unexpected(); }
    @Override public Holder getUncachedNoiseBiome(int x, int y, int z) { throw unexpected(); }
    @Override public int getSeaLevel() { throw unexpected(); }
    @Override public FeatureFlagSet enabledFeatures() { return FeatureFlags.DEFAULT_FLAGS; }
    @Override public WorldBorder getWorldBorder() { throw unexpected(); }
    @Override public List players() { throw unexpected(); }
}
