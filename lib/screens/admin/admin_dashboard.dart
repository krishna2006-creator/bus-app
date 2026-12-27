import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';
import 'package:provider/provider.dart';
import 'package:agni_college_bus_tracker/theme.dart';
import 'package:agni_college_bus_tracker/services/auth_service.dart';
import 'package:agni_college_bus_tracker/services/bus_service.dart';
import 'package:agni_college_bus_tracker/services/location_service.dart';
import 'package:agni_college_bus_tracker/services/request_service.dart';
import 'package:agni_college_bus_tracker/widgets/bus_card.dart';
import 'package:agni_college_bus_tracker/widgets/pop_scope.dart';
import 'package:agni_college_bus_tracker/screens/admin/admin_live_tracking_screen.dart';

class AdminDashboard extends StatefulWidget {
  const AdminDashboard({super.key});

  @override
  State<AdminDashboard> createState() => _AdminDashboardState();
}

class _AdminDashboardState extends State<AdminDashboard> {
  final TextEditingController _busSearchController = TextEditingController();
  bool _showBusList = true;
  String _busSearchQuery = '';

  @override
  void initState() {
    super.initState();
    // Refresh data when dashboard opens
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      context.read<BusService>().initialize();
      context.read<LocationService>().initialize();
    });
  }

  @override
  void dispose() {
    _busSearchController.dispose();
    super.dispose();
  }

  void _showDashboardSettings(BuildContext context) {
    showModalBottomSheet(
      context: context,
      builder: (ctx) {
        return SafeArea(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              ListTile(
                leading: const Icon(Icons.person),
                title: const Text('Profile'),
                onTap: () => Navigator.pop(ctx),
              ),
              ListTile(
                leading: const Icon(Icons.settings),
                title: const Text('Settings'),
                onTap: () => Navigator.pop(ctx),
              ),
              ListTile(
                leading: const Icon(Icons.support_agent),
                title: const Text('Support'),
                onTap: () => Navigator.pop(ctx),
              ),
              ListTile(
                leading: const Icon(Icons.logout),
                title: const Text('Logout'),
                onTap: () {
                  Navigator.pop(ctx);
                  _handleLogout(context);
                },
              ),
            ],
          ),
        );
      },
    );
  }

  Future<void> _handleLogout(BuildContext context) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Logout'),
        content: const Text('Are you sure you want to log out?'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Cancel', style: TextStyle(color: Colors.grey)),
          ),
          ElevatedButton(
            onPressed: () => Navigator.pop(ctx, true),
            style: ElevatedButton.styleFrom(backgroundColor: Colors.red),
            child: const Text('Logout', style: TextStyle(color: Colors.white)),
          ),
        ],
      ),
    );

    if (confirmed == true && context.mounted) {
      final auth = context.read<AuthService>();
      await auth.logout(context);
    }
  }

  @override
  Widget build(BuildContext context) {
    final authService = context.watch<AuthService>();
    if (authService.currentUser == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) context.go('/login');
      });
      return const Center(child: CircularProgressIndicator());
    }
    final busService = context.watch<BusService>();
    final requestService = context.watch<RequestService>();
    final locationService = context.watch<LocationService>();
    final activeTripCount = locationService.allLocations.keys.toSet().length;

    try {
      return AppPopScope(
        canPop: false,
        child: Scaffold(
          body: SafeArea(
            child: SingleChildScrollView(
              child: Column(
                children: [
                  // Header Section
                  Container(
                    padding: const EdgeInsets.all(AppSpacing.md),
                    decoration: BoxDecoration(
                      gradient: LinearGradient(
                        colors: [
                          AppColors.adminBlue,
                          AppColors.adminBlue.withAlpha(204),
                        ],
                      ),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Container(
                              padding: const EdgeInsets.all(10),
                              decoration: BoxDecoration(
                                borderRadius:
                                    BorderRadius.circular(AppRadius.md),
                              ),
                              child: Icon(Icons.admin_panel_settings,
                                  color: AppColors.white, size: 28),
                            ),
                            const SizedBox(width: AppSpacing.md),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    'Admin Dashboard',
                                    style: Theme.of(context)
                                        .textTheme
                                        .titleLarge
                                        ?.copyWith(
                                          color: AppColors.white,
                                          fontWeight: FontWeight.bold,
                                        ),
                                  ),
                                  Text(
                                    'Welcome, ${authService.currentUser?.name ?? "Admin"}',
                                    style: Theme.of(context)
                                        .textTheme
                                        .bodyMedium
                                        ?.copyWith(
                                          color: AppColors.white.withAlpha(230),
                                        ),
                                  ),
                                ],
                              ),
                            ),
                            IconButton(
                              icon:
                                  Icon(Icons.settings, color: AppColors.white),
                              onPressed: () => _showDashboardSettings(context),
                            ),
                            IconButton(
                              icon: Icon(Icons.refresh, color: AppColors.white),
                              onPressed: () async {
                                final busService = context.read<BusService>();
                                final locationService =
                                    context.read<LocationService>();
                                await busService.initialize();
                                await locationService.initialize();
                                if (mounted) setState(() {});
                              },
                              tooltip: 'Refresh data',
                            ),
                            IconButton(
                              icon: Icon(Icons.logout, color: AppColors.white),
                              onPressed: () => _handleLogout(context),
                            ),
                          ],
                        ),
                        const SizedBox(height: AppSpacing.sm),
                        Row(
                          children: [
                            _StatCard(
                              icon: Icons.directions_bus,
                              count: busService.buses.length.toString(),
                              label: 'Total Buses',
                            ),
                            const SizedBox(width: AppSpacing.md),
                            _StatCard(
                              icon: Icons.pending_actions,
                              count: requestService.pendingRequests.length
                                  .toString(),
                              label: 'Requests',
                            ),
                            const SizedBox(width: AppSpacing.md),
                            _StatCard(
                              icon: Icons.trip_origin,
                              count: activeTripCount.toString(),
                              label: 'Active Trips',
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),

                  // Live Location Sharing
                  const Padding(
                    padding: EdgeInsets.fromLTRB(
                      AppSpacing.sm,
                      AppSpacing.md,
                      AppSpacing.sm,
                      AppSpacing.xs,
                    ),
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: Text(
                        'Live Location Sharing',
                        style: TextStyle(
                          fontSize: 20,
                          fontWeight: FontWeight.bold,
                        ),
                      ),
                    ),
                  ),
                  Consumer<LocationService>(
                    builder: (context, locationService, _) {
                      if (locationService.allLocations.isEmpty) {
                        return Padding(
                          padding: const EdgeInsets.fromLTRB(AppSpacing.sm,
                              AppSpacing.xs, AppSpacing.sm, AppSpacing.xs),
                          child: Card(
                            elevation: 2,
                            shape: RoundedRectangleBorder(
                                borderRadius: BorderRadius.circular(12)),
                            child: Padding(
                              padding: const EdgeInsets.all(24),
                              child: Column(
                                children: [
                                  Icon(Icons.location_off,
                                      size: 48, color: Colors.grey.shade400),
                                  const SizedBox(height: AppSpacing.xs),
                                  const Text(
                                    'No active location shares',
                                    style: TextStyle(
                                      fontWeight: FontWeight.w600,
                                    ),
                                  ),
                                  const SizedBox(height: AppSpacing.xs),
                                  Text(
                                    'Student and driver locations appear here while sharing is active.',
                                    textAlign: TextAlign.center,
                                    style: TextStyle(
                                      color: Colors.grey.shade600,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        );
                      }
                      final liveLocations = locationService.allLocations.values
                          .toList()
                        ..sort((a, b) => a.busNumber.compareTo(b.busNumber));
                      return Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: AppSpacing.sm,
                        ),
                        child: Column(
                          children: [
                            const Card(
                              clipBehavior: Clip.antiAlias,
                              child: AdminLiveTrackingMapView(
                                showStatusBar: true,
                                mapHeight: 240,
                              ),
                            ),
                            Card(
                              child: Column(
                                children: liveLocations.map((location) {
                                  final isStudentShare =
                                      location.isSharedByStudent;
                                  return ListTile(
                                    leading: Icon(
                                      Icons.directions_bus,
                                      color: isStudentShare
                                          ? Colors.blue
                                          : Colors.deepOrange,
                                    ),
                                    title: Text('Bus ${location.busNumber}'),
                                    subtitle: Text(
                                      '${isStudentShare ? 'Student' : 'Driver'} sharing - ${location.timestamp.toLocal().toString().split('.').first}',
                                    ),
                                    trailing: const Icon(
                                      Icons.open_in_new,
                                      size: 18,
                                    ),
                                    onTap: () =>
                                        context.push('/admin/live-tracking'),
                                  );
                                }).toList(),
                              ),
                            ),
                          ],
                        ),
                      );
                    },
                  ),

                  // Quick Actions Section
                  const Padding(
                    padding: EdgeInsets.symmetric(horizontal: AppSpacing.sm),
                    child: Text(
                      "Quick Actions",
                      style: TextStyle(
                        fontSize: 20,
                        fontWeight: FontWeight.bold,
                      ),
                    ),
                  ),
                  const SizedBox(height: AppSpacing.xs),
                  Padding(
                    padding: const EdgeInsets.symmetric(
                        horizontal: AppSpacing.sm, vertical: AppSpacing.xs),
                    child: Row(
                      children: [
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.add_circle,
                            label: 'Add Bus',
                            color: AppColors.adminBlue,
                            onTap: () => context.push('/admin/add-bus'),
                          ),
                        ),
                        const SizedBox(width: AppSpacing.sm),
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.announcement,
                            label: 'Announcements',
                            color: AppColors.info,
                            onTap: () => context.push('/admin/announcements'),
                          ),
                        ),
                        const SizedBox(width: AppSpacing.sm),
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.inbox,
                            label: 'Requests',
                            color: AppColors.warning,
                            onTap: () => context.push('/admin/requests'),
                          ),
                        ),
                        const SizedBox(width: AppSpacing.sm),
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.upload_file,
                            label: 'Documents',
                            color: AppColors.studentGreen,
                            onTap: () => context.push('/admin/documents'),
                          ),
                        ),
                      ],
                    ),
                  ),
                  Padding(
                    padding:
                        const EdgeInsets.symmetric(horizontal: AppSpacing.sm),
                    child: Row(
                      children: [
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.group,
                            label: 'Manage Drivers',
                            color: AppColors.adminBlue,
                            onTap: () => context.push('/admin/drivers'),
                          ),
                        ),
                        const SizedBox(width: AppSpacing.sm),
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.notifications,
                            label: 'Notifications',
                            color: AppColors.info,
                            onTap: () => context.push('/notifications'),
                          ),
                        ),
                        const SizedBox(width: AppSpacing.sm),
                        Expanded(
                          child: _QuickActionButton(
                            icon: Icons.feedback,
                            label: 'Feedbacks',
                            color: AppColors.warning,
                            onTap: () => context.push('/admin/feedback'),
                          ),
                        ),
                      ],
                    ),
                  ),

                  // Bus List Section
                  const SizedBox(height: AppSpacing.sm),
                  Padding(
                    padding:
                        const EdgeInsets.symmetric(horizontal: AppSpacing.sm),
                    child: Row(
                      children: [
                        const Text(
                          "Buses",
                          style: TextStyle(
                            fontSize: 20,
                            fontWeight: FontWeight.bold,
                          ),
                        ),
                        const Spacer(),
                        TextButton.icon(
                          icon: Icon(
                            _showBusList
                                ? Icons.expand_less
                                : Icons.expand_more,
                          ),
                          label: Text(_showBusList ? 'Hide' : 'Show All'),
                          onPressed: () =>
                              setState(() => _showBusList = !_showBusList),
                        ),
                      ],
                    ),
                  ),
                  if (_showBusList)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                          horizontal: AppSpacing.sm, vertical: AppSpacing.xs),
                      child: TextField(
                        controller: _busSearchController,
                        decoration: InputDecoration(
                          hintText: 'Search buses by number or route',
                          prefixIcon: const Icon(Icons.search),
                          border: OutlineInputBorder(
                            borderRadius: BorderRadius.circular(AppRadius.md),
                          ),
                          suffixIcon: _busSearchQuery.isNotEmpty
                              ? IconButton(
                                  icon: const Icon(Icons.clear),
                                  onPressed: () {
                                    _busSearchController.clear();
                                    setState(() => _busSearchQuery = '');
                                  },
                                )
                              : null,
                        ),
                        onChanged: (value) =>
                            setState(() => _busSearchQuery = value),
                      ),
                    ),
                  if (_showBusList)
                    ListView.builder(
                      shrinkWrap: true,
                      physics: const NeverScrollableScrollPhysics(),
                      padding:
                          const EdgeInsets.symmetric(horizontal: AppSpacing.sm),
                      itemCount: busService.buses.where((bus) {
                        final query = _busSearchQuery.toLowerCase();
                        return query.isEmpty ||
                            bus.busNumber.toLowerCase().contains(query) ||
                            bus.route.toLowerCase().contains(query);
                      }).length,
                      itemBuilder: (context, index) {
                        final filteredBuses = busService.buses.where((bus) {
                          final query = _busSearchQuery.toLowerCase();
                          return query.isEmpty ||
                              bus.busNumber.toLowerCase().contains(query) ||
                              bus.route.toLowerCase().contains(query);
                        }).toList();
                        final bus = filteredBuses[index];
                        return BusCard(
                          bus: bus,
                          accentColor: AppColors.adminBlue,
                          onTap: () =>
                              context.push('/admin/bus-details', extra: bus),
                          onTrack: () =>
                              context.push('/admin/track-bus', extra: bus),
                          onEdit: () =>
                              context.push('/admin/edit-bus', extra: bus),
                        );
                      },
                    ),
                  const SizedBox(height: AppSpacing.sm),
                ],
              ),
            ),
          ),
        ),
      );
    } catch (e) {
      debugPrint('Error building admin dashboard: $e');
      return Scaffold(
        body: Center(
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              const Icon(Icons.error, size: 64, color: Colors.red),
              const SizedBox(height: 16),
              Text('Error loading dashboard: $e'),
              const SizedBox(height: 16),
              ElevatedButton(
                onPressed: () => setState(() {}),
                child: const Text('Retry'),
              ),
            ],
          ),
        ),
      );
    }
  }
}

class _StatCard extends StatelessWidget {
  final IconData icon;
  final String count;
  final String label;

  const _StatCard(
      {required this.icon, required this.count, required this.label});

  @override
  Widget build(BuildContext context) {
    return Expanded(
      child: Container(
        padding: const EdgeInsets.all(AppSpacing.md),
        decoration: BoxDecoration(
          color: AppColors.white.withAlpha(51),
          borderRadius: BorderRadius.circular(AppRadius.md),
        ),
        child: Column(
          children: [
            Icon(icon, color: AppColors.white, size: 24),
            const SizedBox(height: AppSpacing.xs),
            Text(
              count,
              style: Theme.of(context).textTheme.titleLarge?.copyWith(
                    color: AppColors.white,
                    fontWeight: FontWeight.bold,
                  ),
            ),
            Text(
              label,
              style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: AppColors.white.withAlpha(230),
                  ),
              textAlign: TextAlign.center,
            ),
          ],
        ),
      ),
    );
  }
}

class _QuickActionButton extends StatelessWidget {
  final IconData icon;
  final String label;
  final Color color;
  final VoidCallback onTap;

  const _QuickActionButton({
    required this.icon,
    required this.label,
    required this.color,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      onTap: onTap,
      child: Container(
        padding: const EdgeInsets.symmetric(vertical: AppSpacing.md),
        decoration: BoxDecoration(
          color: color.withAlpha(26),
          borderRadius: BorderRadius.circular(AppRadius.md),
          border: Border.all(color: color.withAlpha(77)),
        ),
        child: Column(
          children: [
            Icon(icon, color: color, size: 28),
            const SizedBox(height: AppSpacing.xs),
            Text(
              label,
              style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: color,
                    fontWeight: FontWeight.w600,
                  ),
              textAlign: TextAlign.center,
            ),
          ],
        ),
      ),
    );
  }
}
